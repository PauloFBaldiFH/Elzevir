# Receiving issues

> Status: task 10.3 ([doc 03](../../architecture/03-reconstruction-strategy.md), Phase 10), approved by Paulo on 2026-12-06 (PR #536). Koha 26.05.05: `C4::Serials::ModSerialStatus`, `_handle_seqno`, `NewIssue`, `DelIssue`, `AddItem2Serial`, `GetPreviousSerialid`, `GetNextExpected`, `serials/serials-edit.pl` (with its template's status list and Item prefill), `serials/serials-collection.pl` (`cud-gennext`, `cud-delete_confirmed`), `t/Serials/ModSerialStatus.t`, `t/db_dependent/Serials.t`, and the `serial`, `serialitems` and `subscriptionhistory` tables.
>
> Delivered in parts: 10.3a the rules (items 1 to 21, in `elzevir-domain`), 10.3b storage and the commands (b1 changing and adding issues, b2 deleting and generating them), 10.3c the staff screens (items 26 to 30), 10.3d the Items an arrived issue adds, and 10.3e the Koha switch of issues, their Items and the received and missing lists (e1 reading Koha's tables, e2 writing them, item 24), with the oracle proof of a year of receiving (e3, item 25).

A subscription's issues are the numbers it expects, receives or misses. Each subscription has at most one **expected** issue ([subscriptions](subscriptions.md), item 13); receiving changes the state of issues, and when the expected one leaves that state, the next one is predicted ([prediction](prediction.md), item 12). Issues belong to the subscription, a record of the library, as Koha's `serial` rows do; an issue that adds Items gives them its numbering as `bf:enumerationAndChronology` (10.3d), which is how the catalog describes it.

## 1. Issues and their states

1. An issue holds its **state**, its **planned date** (Koha: `planneddate`) and **published date** (`publisheddate`), both optional, a **"published on" text** (`publisheddatetext`, item 18), a **note** (`notes`, up to 2,000 characters), which issue of its unit it is, the counters' values that number it, and its **number** as staff typed it when they changed it (Koha: `serialseq`); without one, the number is the pattern's for those values ([frequencies and patterns](frequencies-and-patterns.md), item 18).
2. The states are Koha's, with its codes kept at the edge:

   | State | Koha | Counts as |
   |---|---|---|
   | expected | 1 | expected |
   | arrived | 2 | received |
   | circulating | 21 | (none) |
   | out for binding | 22 | (none) |
   | bound | 23 | (none) |
   | late | 3 | (none) |
   | missing | 4 | missing |
   | missing, never received | 41 | missing |
   | missing, sold out | 42 | missing |
   | missing, damaged | 43 | missing |
   | missing, lost | 44 | missing |
   | not issued | 5 | (item 9.4) |
   | claimed | 7 | (none) |
   | stopped | 8 | (none) |

   Koha's state 6 is "delete": choosing it removes the issue (item 13). Claims (state 7) are made in task 10.4 and stopping (state 8) in task 10.6; receiving can still choose them, as Koha's form offers them.
3. Circulating, out for binding and bound are offered only for an issue that is not the expected one, as in Koha's form.

## 2. Changing issues

4. Staff change one or several issues of a subscription at once. For each, they may change the number, the planned and published dates, the "published on" text, the note and the state; one setting, **skip issues** (0 to 99, Koha: `skip_issues`), applies to the whole change (item 10).
5. A change is refused, with every reason at once, when:
   1. the number is empty or longer than 255 characters;
   2. the "published on" text is longer than 255 characters, or the note longer than 2,000;
   3. the expected issue leaves that state without a published date while the frequency predicts dates: the next date is counted from it (item 8);
   4. the issue changed meanwhile (its version, as every edit in Elzevir);
   5. an issue would become expected while another one is, counting the next expected issue an earlier issue of the same change creates (item 8): a subscription has at most one expected issue ([subscriptions](subscriptions.md), item 13).

   The change is also refused when it lists no issue, lists one twice, names an issue of another subscription, or skips more than 99 issues. Koha checks none of these; empty numbers and dates are stored and the next issue is then predicted without a date, and a second expected issue is kept. Elzevir refuses them so that prediction cannot stop silently. Nothing of a refused change is written.
6. The issues of one change are applied in the order staff listed them, as Koha's form posts them, so that a change that receives the expected issue and also edits the issue it creates behaves as two changes in a row.

## 3. What a change does

7. A change to any state other than delete writes the issue's number as typed, dates, "published on" text, state and note, and then updates the received and missing lists (items 9 and 11). The lists are kept from the first change on; a subscription without them reads them as empty.
8. When the issue was the expected one, leaves that state and no other issue is expected, the next expected issue is created (Koha: the end of `ModSerialStatus`):
   1. its **date** is the next date after the issue's *new* published date, which issue of its unit it is moving too ([prediction](prediction.md), items 8 to 10); an irregular frequency gives none;
   2. its **number** moves the subscription's counters from where they stand, not from the number staff typed: one step, plus one for each irregular position skipped ([prediction](prediction.md), items 11 and 12), plus the skipped issues of item 10; the subscription keeps the counters' new values, and its version moves, so that a subscription form read before cannot put the old values back;
   3. its planned date is its published date;
   4. its note is the changed issue's note when the library carries notes over (Koha: `PreserveSerialNotes`, item 20), and empty otherwise;
   5. its "published on" text is filled as item 18 says.
9. The **received and missing lists** are texts of issue numbers separated by `; ` (Koha: `subscriptionhistory.recievedlist` and `missinglist`). A change updates them as Koha's `_handle_seqno` does:
   1. when the new state is arrived, or the old one was arrived and the new one is not, the number is **added** to the received list when it is not already an entry; so an issue moved from arrived to another state stays on the received list, as in Koha;
   2. when the new state is expected, arrived, late or claimed, every entry of the number is **removed** from the missing list, with or without `not issued ` before it;
   3. when the new state is one of the missing states, the number is added to the missing list when not already an entry;
   4. when the new state is not issued and the number is not already an entry, `not issued ` and the number are added; Koha's check does not see an earlier `not issued` entry, so marking the same issue not issued twice adds it twice, as in Koha;
   5. a leading `; ` is removed from each list.
10. **Skipping issues** moves the counters of the next expected issue that many more steps, for issues that came out but that the library will never receive; the date moves one step only, as in Koha. It applies only when the change creates the next expected issue.
11. An entry is a part of the list between separators, spaces at its start ignored, compared whole with the number. Koha compares with a regular expression in which only parentheses and braces are escaped, so a number with a dot or other pattern character can also match a different entry (`No. 1` matches `No: 1`); Elzevir compares exactly. The oracle proof's numbers contain no such character.

## 4. Adding an unexpected issue

12. Staff may add an issue the subscription did not expect, with its number (required), dates, "published on" text, note and state, as Koha's "new issue" line. It takes the counters' values where the subscription stands, as Koha's `NewIssue` does, and the received and missing lists are updated as `NewIssue` does: an arrived number is added to the received list, and a missing one to the missing list, unless the number appears in the list *after its first character* (Koha tests `index > 0`), so a number at the very start of the list is added again, as in Koha. Adding an issue never creates another expected issue.

## 5. Deleting issues

13. Deleting an issue (Koha's state 6, from the change or from the list of issues) removes it, and removes the first occurrence of its number, as a whole word, from each list (Koha's `DelIssue`, which leaves the separators: `1; 2; 3` becomes `1; ; 3`). When it was the expected issue and no other is expected, the next expected issue is created as item 8 says, from its published date. From the change, the number, published date and note are those of the form, and the note may pass to the next issue (item 8.4); a deleted expected issue needs its published date as item 5.3 says. From the list of issues, they are the stored ones and no note passes, as Koha sends an empty note there.
14. Deleting from the list of issues may also delete their Items (a tick box in the confirmation, off by default, as Koha's `delitems` question); an Item that cannot be deleted (on loan, waiting for a hold or in transit, as the catalog refuses) stays, and staff are told which by barcode (Koha: `safe_delete`, `error_delitem`). Without the tick box, the Items stay and lose their link to the deleted issue (Koha: `serialitems` rows go with the issue, by `ON DELETE CASCADE`).

## 6. Generating the next issue

15. From the list of issues, **generate next** (Koha: `cud-gennext`) marks the expected issue late and creates the next expected issue as item 8 says; with a count N (1 to 99), it marks N expected issues arrived one after the other instead, stopping early once the latest planned date reaches the end date ([prediction](prediction.md), item 14), or after the first when a dated subscription has no end date, where Koha's check fails; an irregular frequency never stops early. Staff may ask for the planned date of each issue it marks, or of the issue it creates when none was expected, to be today (Koha: `date_received_today`). The skipped issues of item 10 apply to each step, and each new expected issue may take the note of the one it follows (item 20).
16. When the subscription has no expected issue, generate next creates one after the issue with the latest published date (an issue without a date counts as published today, as Koha's `GetNextExpected` dates it), from where the counters stand, without changing any issue, as Koha does; without any issue at all it creates the first expected issue on the first issue's date, numbered where the counters stand ([subscriptions](subscriptions.md), item 13), where Koha would count from today.

    Deleting from the list and generating write numbers staff never typed into the lists. Such a number is the pattern's, read as the list of issues shows it: in the subscription's language, a factory pattern through its translated formula, on the issue's published date, else its planned date, else the first issue's date. The interface hands the names and the translated formula to the command, as the writer has no language packs.
17. Receiving and generating are refused on a closed subscription (task 10.6 closes it), as Koha's list of issues hides its receiving actions for a closed subscription (`serials-collection.tt`).

## 7. The "published on" text

18. A subscription may have a **"published on" text** (up to 255 characters) that fills each new issue's own "published on" text when the issue is created: the numbering pattern's placeholders (`{X}`, `{Y}`, `{Z}` and the date placeholders of [frequencies and patterns](frequencies-and-patterns.md), item 7) are replaced as the issue's number replaces them, in the subscription's language. Koha's `published_on_template` is Template Toolkit code, which Elzevir does not run (doc 03, Phase 10, known differences); the switch converts a template that uses only the issue's number and dates and lists the rest (10.3e).
19. Staff edit the text in the subscription form and never see a formula: the form builds it from the same parts as a numbering pattern ([frequencies and patterns](frequencies-and-patterns.md), item 18), and shows the first issue's text.

## 8. Settings

20. Two settings of the library's serials (`[serials]` in `elzevir.toml`, from Koha's preferences by `import-koha-prefs`): `carry_notes` (Koha: `PreserveSerialNotes`, on by default, as Koha's default; 10.3c) and `previous_issue_loanable` (Koha: `makePreviousSerialAvailable`, off by default, item 23); and `[catalog] auto_barcode` (item 22.5).
21. A new permission, **receive issues** (Koha: `serials.receive_serials`), allows every change of items 4 to 17; staff with the subscription permissions alone may only see the issues. The migration that adds it gives it to the staff accounts and profiles that may edit subscriptions, and the Koha switch gives it to holders of `receive_serials`. Every change goes through the writer and the audit log, which names the subscription and the issues, never patron data.

## 9. Items of arrived issues (10.3d)

22. When the subscription **adds Items**, each issue that is arrived after the change and has no Item yet gets Items, as Koha's receiving form makes them (`serials-edit.pl`, which makes Items only for issues whose new state is arrived):
    1. The receiving form offers one **Item block** per such issue, and one for the unexpected line, shown while the issue's state is arrived (Koha's form shows it with its script; without the script it is always shown and used only for arrived issues). An issue that already has Items shows them with a link to the record's Items and gets none.
    2. The block is prefilled from the subscription (Koha: `PrepareItemrecordDisplay` with the subscription's values): the **branch** as home and holding branch, the **shelving place**, the **collection**, the **call number** and the **circulation policy of new Items**; and with the issue's number as the Item's **enumeration**, kept as the statement of its enumeration and chronology (`bf:enumerationAndChronology`), which the MARC export writes to `952 $h` (Koha's script copies the number into `items.enumchron`, `952 $h`, when that field is empty). Staff may change each, and type a **barcode**, a **copy number** and the **number of copies** (1 to 1,000, Koha's `number_of_copies`, which Koha caps at 1,000 and Elzevir refuses above it).
    3. A block is refused, with the issue's number, when it has no circulation policy (Koha's item type is mandatory), when the shelving place or collection is not one of the home branch's (as the Items grid refuses, [Items](../catalog/items.md)), when the barcode, call number, copy number or enumeration is longer than 250 characters (as the Item batch change, [Item batches](../catalog/item-batches.md)), or when it asks for more than one copy with a barcode that does not end in digits (Koha's `C4::Barcodes` cannot count on from it and makes the next copies without a barcode). A refused block refuses the whole change, as every refusal of item 5 does.
    4. Each copy becomes an Item of the subscription's Instance, linked to its issue (Koha: `serialitems`, `AddItem2Serial`); the record's version moves, so the OPAC shows the new Items, and the index is told.
    5. **Barcodes.** The first copy takes the barcode typed; each next copy takes the one before with its final digits counted up by one, keeping their width and growing only past all nines (`ab0099` then `ab0100`; Koha: `C4::Barcodes::next_value`). When the barcode is empty and the library numbers barcodes automatically (`[catalog] auto_barcode = "incremental"`, from Koha's `autoBarcode` by `import-koha-prefs`; off by default), the copy takes the highest all-digit barcode of the catalog plus one (Koha: `max(abs(barcode))` over `items`, which reads a barcode with letters as its leading number; Elzevir counts only barcodes made of digits, an intentional difference); otherwise the Item has no barcode. Koha's other `autoBarcode` formats (`annual`, `hbyymmincr`, `EAN13`) are listed by `import-koha-prefs` and leave the setting off.
    6. A copy whose barcode is already in use is **not made**, and the list of issues reports its barcode with the issue's number; the other copies and the rest of the change are written (Koha: `barcode_not_unique`, which makes the other Items too).
23. When `previous_issue_loanable` is on, each change of an issue that was already stored (not the unexpected line, as Koha) makes the first Item (lowest number) of the subscription's **second latest arrived issue** (by when the issue was created; Koha: `GetPreviousSerialid`, by `serialid`) loanable: its not-for-loan status becomes 0 and, when the subscription names a circulation policy of previous issues, the Item takes it (Koha: `notforloan = 0`, `itype = previousitemtype`). It applies to each such issue right after it is written, in the order listed, before the change makes any Item, as Koha's form does (its Items are made after every issue is written), so an Item made by the same change is never the one made loanable. An Item on loan keeps its loan.

## 10. Koha switch and proof (10.3e)

24. The switch brings `serial` (each issue with its state, dates, texts, note and counters, by its Koha number in `koha_keys`), `serialitems` (the link from an issue to its Items, by `itemnumber`) and the received and missing lists of `subscriptionhistory`. A subscription's expected issue comes with it, so the switched subscription predicts from where Koha stood. Routing notes come with task 10.7.
    1. **Each issue** of a switched subscription comes with its state (Koha's code, item 2), its planned and published dates, its "published on" text (`publisheddatetext`), its note, its claim count and last claim date (`claims_count`, `claimdate`; [late issues and claims](late-issues.md), item 13) and its number as Koha shows it (`serialseq`), stored as typed (item 16), so that it reads as it did in Koha whatever the pattern now gives. Its counters are `serialseq_x`, `serialseq_y` and `serialseq_z`; an empty counter (Koha leaves the ones a pattern does not use empty) reads as 0, and one that is not a whole number also reads as 0 and is counted in the report. Which issue of its unit it is comes from the subscription (`countissuesperunit`), as Koha keeps it only there.
    2. **Left out and listed** by Koha number: an issue whose subscription did not come or is not in the dump, one with Koha's state 6 (deleted, which Koha's `DelIssue` normally removes) or a state Koha does not have, and, when Koha has more than one expected issue for a subscription (only possible by hand in Koha's database), every expected issue but the one Koha made last (highest `serialid`), since a subscription has one expected issue (item 1). A note longer than 2,000 characters or a number or text longer than 255 is cut and counted; an empty `serialseq` leaves the number to the pattern, and is counted.
    3. **Items.** Each `serialitems` row links the Item the switch brought with that `itemnumber` to its issue; a link whose Item or issue did not come is counted and listed by `itemnumber`.
    4. **The lists.** The received and missing lists come as Koha wrote them (`recievedlist`, `missinglist`), trimmed, whatever the issues say, as Koha never recomputes them. The history's dates and notes (`histstartdate`, `histenddate`, `opacnote`, `librariannote`) come with task 10.5; until then the report lists the subscriptions that have them, as it lists `routingnotes` for task 10.7.
    5. **Order and again.** The issues come after the subscriptions and the Items, one command per subscription, so a refused subscription leaves the others; a subscription that already has issues or lists, from an earlier switch or made here since, is left as it is and counted, so switching again changes nothing. Koha's `serialid` stays in `koha_keys` (kind 19), never in the issue; the audit entry keeps only how many issues came.
    6. **The report** gives the issues brought and those found again, the counts of item 24.1 and 24.2, and the lists of item 24.2 to 24.4 by Koha number, never patron data.
25. A recorded oracle scenario of a year of receiving (arrived, late, missing with each reason, not issued, skipped, unexpected and deleted issues) leaves the same issues, numbers, dates and received and missing lists as Koha, and each arrived issue's Items carry its numbering and export to `952 $h` as Koha's do.
    - **Result** (recorded on the oracle, Koha 26.05.05, 2026-12-11, with `tools/koha-parity/serials_receiving_year.pl`, in `crates/elzevir-store/tests/data/koha-receiving-year-oracle.tsv`; replayed by `crates/elzevir-store/tests/serial_receiving_oracle.rs`). A monthly subscription from 2025-01-15, switched with its first expected issue, goes through 15 submissions of the receiving page: arrived with two copies, late and later arrived, arrived with a note that passes to the next issues (`PreserveSerialNotes` 1), missing and each missing reason, one skipped issue, not issued, an unexpected issue with a copy, a changed published date and text, and the deletion of a not-issued and of the expected issue. After every step both lists match Koha's, including the `not issued ` left behind when Koha's `DelIssue` removes a not-issued number; at the end the 11 issues (numbers, first counter, states, dates, texts, notes), the four Items with their issue and barcode, and the exported `952 $h` match. Koha's final tables, switched into an empty library with its Items, give the same issues, Item links and lists (trimmed, item 24.4).
    - The proof found that the Items made by receiving kept the number as `bf:enumeration`, which the export does not write to `952 $h`; they now keep it as the statement, as the import of Koha's `952 $h` does.

## 11. Screens (10.3c)

26. Staff who may see subscriptions see their issues; the receive issues permission alone also lets staff see them, as Koha's `receive_serials` opens the serials module.
27. A subscription's page shows its **latest issues** (three, as Koha's `StaffSerialIssueDisplayCount` default), the received and missing lists, and a link to the **list of issues**; for staff who may receive, a "Receive" button opens the receiving form on the expected and late issues (Koha: `serials-edit.pl?serstatus=1,3`).
28. The list of issues (`/equipe/periodicos/assinaturas/{id}/fasciculos`, Koha: `serials-collection.pl`) shows every issue, newest first (by published date, then planned date, an issue without either first), with its number as item 16 reads it, its planned and published dates, its "published on" text, its state and its note, and the two lists in full. Each state reads in the interface's language with its own colour, so that expected, arrived, late and missing issues stand apart at a glance. For staff who may receive, and unless the subscription is closed (item 17), each issue has a tick box, and the list offers "Receive or change the ticked issues" (the form of item 29 on them), "Delete the ticked issues" (with a confirmation that names them in the list's order; the versions read when they were ticked go with the answer, so that an issue changed or deleted meanwhile refuses the deletion) and "Generate next" (late, as Koha's button does by default, or a count of arrived issues, with the skipped issues and "planned today" of item 15). Ticking nothing before an action says so, and the list keeps what was ticked and typed after a refusal.
29. The receiving form (`/equipe/periodicos/assinaturas/{id}/receber`) shows one block per issue, in the order of the list, each with its number (prefilled as item 16 reads it, so that it is stored as shown), planned and published dates, "published on" text, note and state (only the states item 3 offers), and one line for an issue the subscription did not expect, left out when its number is empty. Without `fasciculo` in the address it opens on the expected and late issues; with it, on the issues it names. One field, skip issues, applies to the whole change. The added line goes in the same change, after the listed issues, as Koha's form creates its new issue last, so that a refusal of either writes nothing. Choosing arrived or claimed puts today in the issue's planned date, and another state puts back the date it had, as Koha's form does with its script; without the script, staff type it. A refused change shows every reason at its issue and keeps what staff typed; nothing is written (item 5). After a change made meanwhile (item 5.4), the form shows what staff typed over the latest version of each issue, to check and save again.
30. Changes, deletions and "generate next" return to the list of issues with a line that says what happened (how many issues changed, deleted or generated; "generate next" counts the issues it created, which can be fewer than asked when the subscription ends, item 15).

## 12. Out of scope

- Late marking, claims and the vendor (task 10.4, [late issues and claims](late-issues.md)); the history screen, the manual history (Koha: `manualhistory`) and the issues shown in the OPAC (task 10.5); renewal, closing and stopping (task 10.6); routing lists and routing notes (task 10.7).
- Koha's alert to subscribed patrons when an issue arrives (`letter`), which the 10.0 count found unused.
