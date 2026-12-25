# Offline circulation by file

> Status: evolution roadmap card `W6-02`, under
> [ADR 0041](../../adr/0041-offline-circulation-by-file.md). Pull request 1
> (items 1 to 16) reads both files and gives each line its identity. Pull
> request 2 (items 17 to 26) receives and applies the lines and holds the
> contradictions. Pull request 3 (items 27 to 32) brings the module, the
> screens, and the choices. Items of pull requests 2 and 3 are the plan until
> each is on `main`.

When the server or the network stops, people still leave with books. The desk
notes what was done, in Koha's desk tool or in a spreadsheet, and hands the file
in later. Two promises (Paulo, 2026-12-24): **sending the same file again never
duplicates a loan or a payment, and every conflict is shown to the staff.**

## 1. The line and its identity

1. **The line.** The unit is the line, not the file. A line has a moment, to the
   second, and one of three acts: a **checkout** (card and barcode), a **return**
   (barcode), or a **payment** (card and an amount above zero).
2. **Its identity.** A line is the same line in every file when it has the same
   branch, moment, act, card, barcode, and amount, and the same place among the
   lines of its file that are equal in all of that. The number that a `.koc`
   writes after the time is not part of it.
3. **Sending again.** A file sent any number of times, whole or in pieces, under
   any name, gives the same set of lines as when it is sent once.
4. **An equal line in the same file** is a **repeat**. It may be one act written
   twice, as when a file is joined to a copy of itself, or two acts in the same
   second. No program can tell, so a repeat never charges, lends, or pays by
   itself: a repeated checkout or return changes nothing and is listed as already
   applied, and a repeated payment waits for a person.
5. **Order.** Lines are applied by their moment. Lines of the same second keep
   the order of the file.

## 2. The files

6. **Which one it is** is read from the content, never from the name: a first
   line with `Version=` is a `.koc`; the start of a ZIP is a workbook; anything
   else is a text table.
7. **`.koc` 1.0** (Koha: `offline_circ/process_koc.pl`). A heading, then one line
   an operation, with tabs: the date, the time, and a number that is ignored;
   then `issue` with card and barcode, `return` with barcode, or `payment` with
   card and amount.
8. **Another version** is refused, saying which. Koha warns and processes it all
   the same, though the same words may mean something else there.
9. **The spreadsheet** is an `.xlsx` or `.ods` workbook (its first sheet with
   content) or a text table with commas, semicolons, or tabs, in UTF-8 or
   Latin-1. Its first line names four columns, in any order: **time**, **act**,
   **card**, and **barcode or amount**. Other columns are ignored. A column
   missing, or named twice, refuses the file and says which.
10. **Words.** The names of the columns and of the acts are those of the interface
    in each of its languages, without regard to case, accents, or signs.
11. **The moment** is `2026-12-07 10:30`, with or without seconds, with a space or
    a `T` between the two; or the date as the library writes it
    (`07/12/2026`, `07.12.2026`, `12/07/2026`); or the number by which a workbook
    keeps a date. A date without a time is not a moment.
12. **The time zone** is the library's, since neither file states one. The preview
    shows the first and the last moment, so that a person notices a wrong clock.
13. **The amount** has a point or a comma and at most two decimals. `1,234` is not
    read, because it may be one thousand or one and a bit.
14. **The card of a return** is not read: the loan says who had the Item.
15. **A line that cannot be read** does not stop the others. It is listed with its
    number in the file and what is wrong: the moment, the act, the card, the
    barcode, or the amount. It is not received, and the file can be corrected and
    sent whole again. The last line of a text file that does not end with a line
    break counts as cut, because `1` may have been `10.00`.
16. **Limits.** 8 MiB and 10,000 lines a file, 32 characters a card, 64 a barcode.
    A file over a limit is refused whole.

## 3. Receiving and applying (pull request 2)

17. **Receiving** keeps each line under its identity, by a unique key. A line
    already there is answered "already applied", or as it stands. The file itself is
    not kept: only who sent it, when, its hash, and its counts.
18. **One transaction a line** writes the operation and its mark together. A stop
    halfway leaves no line half done, and sending again goes on from there.
19. **By the desk's own commands**, with the line's moment as "now". The due date
    counts from it, and a fine from the return's.
20. **A fact beats a rule.** The person has already left with the book. A debt, a
    limit, or an expired card does not refuse the line: the loan is recorded, and
    the rule is written on it as a desk exception
    ([desk exceptions](desk-exceptions.md)).
21. **Only a contradiction waits for a person:**

    | # | Situation | What happens |
    |---|---|---|
    | a | Card unknown | Waits: give the right one, or discard with a reason |
    | b | Barcode unknown | Waits, in the same way |
    | c | The Item was lent to somebody else after the line's moment | Waits, showing both |
    | d | The Item is set aside for somebody else | Waits |
    | e | A payment of more than is owed | Waits |
    | f | A payment equal to another of the same file | Waits (item 4) |
    | g | A moment in the future | Waits |
    | h | A moment older than the library's choice | Waits |

22. **Lent to somebody else before the line's moment:** that loan is returned at
    the line's moment and the new one is recorded, as in Koha. Both are listed.
23. **Already lent to the same patron** since before the line's moment: Koha renews
    the loan, and charges the fine of an overdue one. The line is a checkout and
    not a renewal, so it waits, showing the loan, unless the loan began at that very
    moment, when it is the same act and the line is already applied.
24. **A return of an Item not on loan** is recorded as seen, and goes on to holds
    and transfers. **Of an Item somebody waits for:** applied, and the Item is set
    aside for them, with "separate this book" in the result.
25. **Nothing leaves the list without an end:** applied, already applied, or
    discarded, with who and why.
26. **Personal data.** An applied line loses its card number when its loan loses
    its patron ([LGPD](lgpd.md)).

## 4. Module, screens, and choices (pull request 3)

27. **The module** `offline` starts off ([modules](../operations/modules.md)). It
    is not switched off while a line waits for a person.
28. **The permission** "send and decide offline operations".
29. **Surfaces.** "Offline operations" in the Circulation hub, with the count of
    what waits; the loan on the patron record says "made offline, sent on…"; a
    column of origin in the reports of loans; the History of the Item, the patron,
    and the file. The spreadsheet to fill in is handed out there, with its cells as
    text, so that a barcode keeps its zeros. OPAC, API, and SIP2 gain nothing, and
    [SIP2](sip2.md) goes on refusing offline transactions (item 29 there).
30. **Choices of the library:** how old a line may be, and whether a file may bring
    payments.
31. **The switch from Koha** brings nothing. It says how many lines wait in
    `pending_offline_operations` and asks for them to be processed there first.
32. **No list of patrons goes out.** Koha exports every patron, with name, address,
    and date of birth, to the desk tool. That is left out, for privacy.

## 5. What Koha does, recorded

`tools/koha-parity/offline_circulation.pl` ran on the oracle (Koha 26.05.06,
2026-12-25), in a transaction undone at the end, with fictional patrons and with
notices, jobs, and the index stubbed. The answers are in
`crates/elzevir-store/tests/data/koha-offline-oracle.tsv`: 14 cases by the queue
(`ProcessOfflineOperation`) and by the file (the functions of
`offline_circ/process_koc.pl`). The branch is closed on Sundays and on 24 and
25 December; the rule lends for 14 days.

| Case | Koha, by the queue | Elzevir |
|---|---|---|
| Due date of a past checkout | From the line's moment, moved past closed days: 7 December gives 21 December; 10 December gives 26 December | The same (parity, item 19) |
| Lent to somebody else before | That loan ends at the line's moment | The same (item 22) |
| Lent to somebody else after | Lends over it, and ends the newer loan at a moment before it began | Waits (item 21c) |
| Lent to the same patron | Renews, and charges the overdue fine (7.00) | Waits (item 23) |
| Set aside for somebody else | Lends, and puts the hold back in the queue | Waits (item 21d) |
| The same checkout twice | Renews: due on 8 January and not on 26 December | Once (items 3 and 4) |
| The same payment twice | Pays twice: 10.00 owed, then 7.00, then 4.00 | Once (items 3 and 4) |
| Return of an Item not on loan | "Item not issued.", nothing recorded | Recorded as seen (item 24) |

By the file, Koha 26.05.06 stops with an error right after the first line that
lends or renews, so the rest of the file is not processed. It also drops the time
of day: a loan of 10:30 begins at 00:00. Neither is reproduced.

## 6. Tests

- `elzevir-domain`, `offline`: identity, order, and two properties: a file sent any
  number of times, whole or cut, is received once; joined to another file or to
  itself, it brings no other line that applies without a person.
- `elzevir-app`, `offline_file`: both files, both languages, the faults of a line,
  the refusals of a file, the limits, and two properties: a file cut at any byte
  invents no line, and no bytes stop the reader.
- `fuzz/fuzz_targets/offline_file.rs`: the reader against arbitrary bytes.
