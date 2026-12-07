# Subscriptions

> Status: task 10.2c ([doc 03](../../architecture/03-reconstruction-strategy.md), Phase 10), approved by Paulo on 2026-12-06 (PR #536). Koha 26.05.05: `C4::Serials::NewSubscription`, `ModSubscription`, `DelSubscription`, `GetSeq`, `serials/subscription-add.pl` (with `_guess_enddate`), `serials/showpredictionpattern.pl`, `serials/serials-search.pl`, `serials/subscription-detail.pl`, the form's script `koha-tmpl/intranet-tmpl/prog/js/subscription-add.js` and the `subscription` table.
>
> Delivered in parts: 10.2c1 the rules (items 1 to 14, in `elzevir-domain`), 10.2c2 storage, the first expected issue, the `bf:Serial` class, permissions and the index, 10.2c3 the staff screens, and 10.2c4 the Koha switch with the oracle proof.

A subscription is the library's standing order for a serial: which Instance it receives, where new Items go, when issues come out ([frequencies and patterns](frequencies-and-patterns.md)), how they are numbered and for how long. Prediction itself is in [prediction](prediction.md). The BIBFRAME ontology has no class for a subscription, so it is a record of the library, like a circulation policy (doc 03, rule 4); what it says about the serial itself goes to the Work's `bf:Serial` class (item 17).

## 1. What a subscription holds

1. A subscription holds:
   1. the **Instance** it receives (Koha: `biblionumber`), required;
   2. where new Items go: the **branch** (required, Koha's `branchcode`), and optionally the **shelving place** (`location`), the **collection** (`ccode`) and the **call number** (`callnumber`, up to 255 characters), and whether receiving an issue **adds Items** (`serialsadditems`; the Items themselves are task 10.3);
   3. the **frequency** and the **numbering pattern** (`periodicity`, `numberpattern`), both required;
   4. the counters' **starting values** and the issues already counted toward each counter's next step (`lastvalue1` to `3`, `innerloop1` to `3`), and the **language** whose day, month and season names print the numbers (`locale`; empty means the library's language, [frequencies and patterns](frequencies-and-patterns.md), item 9);
   5. the **first issue's date** (`firstacquidate`), required;
   6. the **irregular issues**, positions that will not come out, and whether their numbers are skipped too ([prediction](prediction.md), item 3; Koha: `irregularity`, `skip_serialseq`);
   7. the **start date** (`startdate`), required, and either a **length** in issues, weeks or months (`numberlength`, `weeklength`, `monthlength`), or an **end date** typed by the library (`enddate`), or both;
   8. a **grace period** in days before an expected issue is late (`graceperiod`, 0 to 365; lateness is task 10.4);
   9. a **note** shown in the OPAC (`notes`) and a **staff note** (`internalnotes`), each up to 2,000 characters;
   10. its **state**, open or closed (`closed`; closing and reopening are task 10.6), and who created it and when (the audit log, item 26).
2. Koha's vendor (`aqbooksellerid`) comes with task 10.4, the cost and fund with Phase 11, the alert notice (`letter`), the manual history and the issues shown to staff and the OPAC with task 10.5, the "published on" text and the Item types of new and previous issues with task 10.3, and the issues preselected in the collection table are not kept (a display preference of Koha's table). Mana KB sharing is out of scope.

## 2. Rules

3. A subscription is refused, with every reason at once, when:
   1. the first issue's date or the start date is missing;
   2. it has neither a length nor an end date (Koha's form: "You must choose a subscription length or an end date");
   3. a length is below 1 or above 9,999;
   4. the end date is before the start date;
   5. the grace period is outside 0 to 365 days;
   6. an irregular position is below 1, or there are more than 1,000 of them;
   7. a starting value or a counted issue is outside the pattern's number range ([frequencies and patterns](frequencies-and-patterns.md), item 10.6), or a counted issue is below 0;
   8. the call number or a note is longer than allowed;
   9. the frequency is irregular and the length is in weeks or months: Koha's form offers only a number of issues then (`frequencyload` in the form's script).

   Koha's form checks items 3.1, 3.2 and 3.9 only; the other limits are Elzevir's, so that a typing slip does not store a subscription of 90,000 issues or one that ends before it starts.
4. The Instance, branch, place, collection, frequency and pattern must exist; a new subscription, or one whose frequency or pattern changes, cannot take a retired frequency or pattern ([frequencies and patterns](frequencies-and-patterns.md), item 13). These are checked when the subscription is written (10.2c2).
5. A new subscription's starting values default to each counter's reset value (the number its first issue shows, `setto`), and its counted issues to 0. The library may change them, as Koha's "Begins with" and "Inner counter" fields allow, for a serial already under way.

## 3. End date

6. When the library types an end date, it is kept. Otherwise the end date is computed from the length, as Koha's form computes it (`_guess_enddate`):
   1. a length in **issues** counts from the first issue's date: the number of issues times the units per issue, divided by the issues per unit, in the frequency's unit, the fraction dropped (so 3 issues of a frequency with two a month is one month, and 12 issues of one a month from 15 January end on 15 January next year);
   2. a length in **weeks** is the start date plus 7 days a week;
   3. a length in **months** is the start date plus the months, on the month's last day when shorter;
   4. an irregular frequency with a length in issues has no end date, as in Koha (`GetExpirationDate` returns the empty end date).
7. A day or week step adds days; a month or year step lands on a shorter month's last day ([prediction](prediction.md), item 8.1). Koha's form and `GetExpirationDate` ([prediction](prediction.md), item 13) can give different end dates for the same length in issues (the form counts units, `GetExpirationDate` counts predicted issues and skips irregular ones); a new subscription stores the form's, as Koha does, and renewal (task 10.6) uses `GetExpirationDate`, as Koha does.

## 4. Preview

8. Before saving, the form shows the issues the subscription will receive (Koha's "Test prediction pattern", `showpredictionpattern.pl`): the first issue at its date, numbered from the starting values, and each next one by the frequency and the pattern ([prediction](prediction.md), items 8 and 11), each with its position, date, weekday and number.
9. The preview lists every position, irregular or not, as Koha's does: an irregular position keeps its date and number, and is marked "will not come out". Each position after the first has a tick box; ticking it makes the position irregular (Koha: the `irregularity` check boxes), and the next preview marks it. The first issue has none, and neither has an irregular frequency, as in Koha. For one issue a day, Koha also offers a box per weekday that ticks every issue on that weekday (`daily_options`); the form offers the same (item 23.9).
10. The preview stops after the length: after that many issues; at the first date on or after the first issue's date plus the weeks or months; and at the first date on or after a typed end date. It never shows more than 1,000, as Koha's loop. Without a length or an end date (which saving refuses, item 3.2) Koha shows 1,000 issues; Elzevir shows the first 24, enough to check the pattern.
11. An irregular frequency predicts no date, so its preview lists the issues without dates, each numbered in turn, up to the length in issues, as Koha's does.
12. Koha requires pressing "Test prediction pattern" before saving; Elzevir shows the preview whenever the frequency, pattern, first issue's date, starting values, language or length change, so there is nothing to forget.

The preview is proved against Koha's preview page on the oracle: `tools/koha-parity/serials_preview.py` asks `showpredictionpattern.pl` (a page that only reads) for each frequency of the copy, from 15 January, 29 February and 31 January, with lengths of 7 issues, 6 weeks and 4 months and with 30 issues and a typed end date, numbered by the "Number" pattern; the 150 previews in `crates/elzevir-domain/tests/data/koha-preview-oracle.tsv` (2026-12-06) are the ones Elzevir shows, dates, numbers and tick boxes alike.

## 5. The first expected issue

13. Saving a new subscription creates its first **expected issue**: dated the first issue's date (planned and published), numbered from the starting values (Koha: `GetSeq`, with the subscription's counters, and `serialseq_x` to `z` keeping the values). Its issue of its unit is 1 ([prediction](prediction.md), item 4). Koha creates it even when position 1 is irregular, and so does Elzevir. Receiving it, and the next expected issue, are task 10.3.
14. The edit form shows the expected issue's date (Koha: "next issue publication date"). Changing it moves the expected issue, planned and published date alike (`ModNextExpected`), and when the expected issue is still the first one, the first issue's date moves with it, as Koha's form does. Once an issue has arrived its number does not change; numbers are edited on the receiving screen (task 10.3). While no issue has arrived, saving the form makes the expected issue again from the starting values and the first issue's date, so that it agrees with the preview; Koha keeps the expected issue as it was and only the next ones follow the new values. This is an intentional difference.

## 6. Storage, catalog and permissions (10.2c2)

15. Every change goes through the writer thread and the audit log, with the staff member and the change (Koha's `SubscriptionLog` is always on).
16. Deleting a subscription deletes its expected issue. Deleting one with arrived, missing or other issues is refused with their count, and the hint to close it instead (task 10.6); Koha deletes them all (`DelSubscription`). Elzevir refuses, since those issues are the library's record of what it received; this is an intentional difference.
17. Saving a subscription gives the Instance's Work the `bf:Serial` class when it lacks it, as Koha sets `biblio.serial` (`NewSubscription`); the Work's version moves, so the OPAC shows it again. Deleting the last subscription leaves the class, as Koha leaves `biblio.serial`.
18. A frequency or pattern in use by a subscription cannot be deleted ([frequencies and patterns](frequencies-and-patterns.md), item 14), and the frequency and pattern lists show how many subscriptions use each (with the screens, 10.2c3).
19. Three new staff permissions, "Create subscriptions", "Edit subscriptions" and "Delete subscriptions" ([staff profiles](../operations/staff-profiles.md)); Koha's `serials` sub-permissions `create_subscription`, `edit_subscription` and `delete_subscription` map to them in the switch, and its whole `serials` module gives all three.

## 7. Search (10.2c2)

20. Subscriptions are in the Tantivy index. Staff search them by the Instance's title and ISSN, the branch, the call number and the state (open, closed or expired); the vendor joins with task 10.4. The search matches as the catalog search does: words in any order, accents and case ignored.
    1. The subscriptions have an index of their own, in a folder inside the catalog index's (so a restore sets both aside and rebuilds both), kept by the same indexer from the same effect outbox, with its own cursor: saving or deleting a subscription asks for its document again, and a change to an Instance asks again for the documents of its subscriptions, so a new title or ISSN is found at once. A new or dropped index is rebuilt from the whole outbox.
    2. The words are those of the Instance's title, its ISSNs (as written and without the hyphen, so `0034-7280` and `00347280` both find it) and the call number. Every word typed must match.
    3. The branch is a filter by the branch the subscription's Items go to. The state is a filter: closed (task 10.6), expired (not closed, with an end date before today in the library's time zone, as Koha's `HasSubscriptionStrictlyExpired`) or open (the rest). Koha's search splits only open and closed (`serials-search.pl`); the expired state is an addition. Expiry is decided when searching, from today's date, so it needs no reindex as days pass.
    4. The results come by title, as the catalog listing sorts it (accents and case ignored), then by subscription number, with their total. Koha's `SearchSubscriptions` gives them in table order.
21. Koha's serials search (`serials-search.pl`) also searches by publisher, vendor, location and expiry date range; the publisher comes from the Instance, and the expiry range comes with task 10.6.

## 8. Screens (10.2c3)

The screens come in parts: the list (c3a), a subscription's page (c3b), the form (c3c1 and c3c2), and deleting, the record's link and the counts on the frequency and pattern lists (c3d).

22. A staff page under Serials, "Subscriptions", lists subscriptions with the search of item 20, each row with its title, ISSN, branch, call number, frequency, the next expected issue's number and date, its end date and its state. "New subscription" asks for the Instance first (search by title or ISSN), as Koha's form does, and the Instance's record offers "New subscription" too.
    1. The page is `/equipe/periodicos/assinaturas`, an entry of the drawer beside the frequencies and patterns. Staff with any of the three subscription permissions (item 19) see it; the others get 403, as Koha asks for any `serials` permission (`serials-search.pl`).
    2. Its address carries the search (`busca`), the branch (`biblioteca`), the state (`situacao`: `open`, `expired`, `closed` or `all`) and the page (`pagina`); the list opens on the open subscriptions. It shows 50 rows a page, with the total and links to the pages before and after.
    3. The expected issue's number is drawn with the subscription's pattern, its counters' values and its date, with day, month and season names in the subscription's language, or the library's when it has none. A subscription with no expected issue shows a dash.
    4. On the catalog page, an Instance whose Work is a serial (`bf:Serial`, which Leader/07 `s` or `b` gives on import) offers "Subscription" among its card's actions, for staff with "Create subscriptions"; it opens `nova?instancia={id}` (item 23.2). Koha offers "New subscription" on every record; Elzevir offers it only on serials, so that every book's card does not carry it, and other Instances are still chosen from the list's "New subscription".
    5. The frequency and pattern lists ([frequencies and patterns](frequencies-and-patterns.md), item 16) have a column "Subscriptions" with how many subscriptions use each row, or "No subscriptions" (item 18), so that the library sees which rows can be deleted and which only retired.
23. The subscription form groups the items of item 1 in two steps as Koha's form does, the order and where new Items go, then the prediction, with the preview (items 8 to 12) after it. The counters' starting values sit under each counter's name, in the words of the pattern page ([frequencies and patterns](frequencies-and-patterns.md), item 18), never as `{X}`. Every refusal of item 3 shows beside its field.
    1. The form comes in two parts: c3c1 the fields, saving and the choice of the Instance, and c3c2 the preview after the fields with its tick boxes (items 8 to 12 and 23.9), kept up to date as the fields change.
    2. "New subscription" is `/equipe/periodicos/assinaturas/nova`, for staff with "Create subscriptions", from a button on the list. Without an Instance it asks for one: a search by title, ISSN or any words of the catalog's staff search, listing up to 10 Instances, each leading to `nova?instancia={id}`. The record's own link (c3d) opens that address at once. The Instance chosen shows above the form with a link to choose another.
    3. Editing is `/equipe/periodicos/assinaturas/{id}/editar`, for staff with "Edit subscriptions", from a button on the subscription's page. It sends back the version read; a change made meanwhile is refused with the message of item 14's `Stale`.
    4. The first part, "Where issues go", holds the branch, shelving location and collection (each listed under its branch's name), whether receiving adds Items, the call number, and the two notes. The second, "Prediction", holds the frequency and the pattern (retired ones are offered only when the subscription already has them), the language of the names, the first issue's date, the start date, the length (a number and issues, weeks or months), the end date, and the grace period.
    5. Under the pattern, each counter the pattern has shows its starting value under the counter's name (the pattern's, or "Number 1" to "Number 3" when it has none), and, only for a counter that moves every few issues, the issues already counted toward its next step. A new subscription's fields start at item 5's values; when the pattern changes before saving, the new pattern's starting values are taken.
    6. The edit form also shows the expected issue's date (item 14). Irregular positions the preview has no tick box for (the first issue, those past the length, and every position of an irregular frequency) are kept as they are.
    7. A new subscription's start date and first issue's date start at today, and its length at 12 issues, so that a monthly subscription for a year needs no typing; Koha's form starts them empty. A library with one branch finds it chosen.
    8. A refused form comes back with what was typed and the reasons beside their fields; a saved one opens the subscription's page.
    9. The preview, "Issues it will receive", follows the prediction fields: a table of position, number, date with its weekday, and "Does not come out", with the tick box of item 9 on every dated position after the first, and the choice that positions that do not come out skip their numbers. It scrolls within itself when long. For one issue a day it offers a box per weekday, Monday first; ticking one ticks every issue on that day, unticking it unticks them, and a box shows ticked when every issue on its day is. While the frequency, pattern, first issue's date or a counter is missing or refused, it says what is missing instead, and the positions already ticked are kept.
    10. A change to a field that dates or numbers the issues draws the preview again in the background, and the counters too when the pattern changes, without moving the focus or the list's scroll (item 12). Without the script, the button "Show the issues again" and the Enter key in a field post the form to draw it again, never to save it; only "Save subscription" saves. The weekday boxes work the same with or without the script.
24. A subscription's page shows what it holds, its first issue, its expected issue, its end date and its preview, with "Edit" and "Delete" by permission. Each page has its own address under `/equipe/periodicos/assinaturas`, works by keyboard, and is checked on desktop and phone, in light and dark.
    1. The page is `/equipe/periodicos/assinaturas/{id}`, opened from the title in the list, for the staff of item 22.1; a subscription that does not exist answers 404. "Edit" opens the form (item 23.3) and "Delete" is item 24.4.
    2. It shows the title, ISSNs and state of item 22, the expected issue as in item 22.3, then two groups: where issues go (branch, shelving place, collection, whether receiving adds Items, call number) and the prediction (frequency in words, numbering pattern, language of the names, first issue, start, length, end date typed or computed, grace period, irregular positions and whether they skip their numbers). The OPAC note and the staff note follow when written.
    3. The preview of item 8 is drawn from the first issue with the names of item 22.3; the page shows its first 12 issues, irregular ones marked, and says how many more the subscription has.
    4. Staff with "Delete subscriptions" find "Delete this subscription" at the end of the page, folded, with a warning that it cannot be undone and a confirm button; it posts to `{id}/apagar` with the version read. A deleted subscription leads back to the list, which says so. A refusal of item 16 (with the count of issues already handled) or a change made meanwhile comes back on the page, with the reason above it and the delete part open. Other staff get 403.

## 9. Koha switch (10.2c4)

The switch comes in parts: reading `subscription` and its rules (c4a), writing and the report (c4b), and the proof on the oracle (c4c).

25. The switch reads `subscription` and keeps each row's Koha number in `koha_keys`, so that issues (task 10.3), history (10.5) and routing lists (10.7) find their subscription. Each subscription takes its Instance, branch, place, collection, frequency and pattern by their switched Koha numbers and codes; one whose Instance, frequency or pattern did not arrive is refused with its Koha number in the report. Koha's expected issue arrives with task 10.3's `serial` switch; until then a switched subscription has no expected issue.
    1. Koha's columns become: `biblionumber` the Instance; `branchcode` the branch; `location` the branch's shelving place with that Koha code; `ccode` the branch's collection with that code; `serialsadditems` whether receiving adds Items; `callnumber` the call number; `notes` the OPAC note; `internalnotes` the staff note; `periodicity` and `numberpattern` the frequency and pattern; `locale` the language (item 27); `lastvalue1` to `lastvalue3` and `innerloop1` to `innerloop3` where the counters stand (a NULL value is 0), and `countissuesperunit` which issue of its unit the next one is, as Elzevir keeps them (item 13); `firstacquidate` the first issue's date; `startdate` the start; `numberlength`, `weeklength` and `monthlength` the length, the first above 0 in that order, as `GetExpirationDate` reads them; `graceperiod` the grace period; `irregularity` and `skip_serialseq` the irregular positions and whether they skip their numbers; `closed` whether it is closed.
    2. Koha's `enddate` is kept as a typed end date when the length does not give it (a renewal moved it, or the library typed it), so that every switched subscription ends when Koha said; when the length gives the same date, it stays computed. The report counts the typed ones.
    3. A subscription does not come, and the report lists it with its Koha number and why, when it has no record, no frequency or pattern (NULL, or one the switch does not bring, such as a frequency whose rule Elzevir refuses), a `countissuesperunit` outside 1 to 99, or breaks a rule of item 3 (no first issue's date or start, no length and no end date, a grace period over 365 days, a counter out of range, an irregular frequency counted in weeks or months), with the rule's message. Notes and call numbers longer than Elzevir keeps are cut and counted instead.
26. Koha's values the subscription does not hold (item 2) are listed in the report by subscription, when set (not empty and not 0), so the library knows what to bring by hand: the vendor, cost and fund (`aqbooksellerid`, `cost`, `aqbudgetid`; tasks 10.4 and Phase 11), the alert notice (`letter`), `distributedto`, `manualhistory`, the issue counts shown (`staffdisplaycount`, `opacdisplaycount`), the item types (`itemtype`, `previousitemtype`), `published_on_template` (task 10.3), `preselect_issues_in_collections_table`, `reneweddate` (task 10.6) and `mana_id`. `librarian` becomes the audit entry's staff member when it names a switched staff member.
27. Koha's `irregularity` text is split at `;` into positions (as `C4::Serials` reads it); a part that is not a whole number above 0 is listed and dropped. A `locale` of `en` or a regional English (`en-GB`) becomes English, `pt-BR` Portuguese; any other becomes empty (the library's language), and the report lists it.
28. The switch is proved on the oracle with fictional subscriptions inside a transaction undone at the end: for each, the end date Koha stored and the next 24 issues Koha predicts from it are the ones Elzevir has and predicts.

## 10. Out of scope

- Receiving, late issues, claims, history, renewal, closing, expiry worklists and routing lists (tasks 10.3 to 10.7).
- Koha's additional fields on subscriptions (`additional_fields`), which the 10.0 count found unused; the switch report lists any it finds.
- Mana KB.
