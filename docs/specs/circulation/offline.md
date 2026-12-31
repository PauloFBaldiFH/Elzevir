# Offline circulation by file

> Status: evolution roadmap card `W6-02`, under
> [ADR 0041](../../adr/0041-offline-circulation-by-file.md). Pull request 1
> (items 1 to 16) reads both files and gives each line its identity. Pull
> request 2 (items 17 to 26) receives and applies the lines and holds the
> contradictions. Pull request 3 (items 27 to 38) brings the module, the
> screens, and the choices. The card closes at N3 for the due date of a past
> checkout and at N2, awaiting N4, for the rest. Section 7 is card `H-03`, the
> desktop window that records by itself what this file only receives.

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
   missing, or named twice, refuses the file and says which. Rows and columns left
   empty at the end of a sheet do not count, which LibreOffice writes to the last one;
   a workbook larger than what is read says so, and what to do.
10. **Words.** The names of the columns and of the acts are those of the interface
    in each of its languages, or another common word for the same, without regard to
    case, accents, or signs.
11. **The moment** is `2026-12-07 10:30`, with or without seconds, with a space or
    a `T` between the two; or the date as the library writes it
    (`07/12/2026`, `07.12.2026`, `12/07/2026`); or a cell of a workbook with the
    format of a date, or the number by which a workbook keeps one. A date without a
    time is not a moment.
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
    already there is counted as known and is not touched. The file itself is not
    kept: only who sent it, when, its hash, and its counts. Sending the very same
    file again says when it was last sent.
18. **One transaction a line** writes the operation and its mark together. A stop
    halfway leaves no line half done, and going on starts at the first line not
    looked at. When the desk's command refuses a line for a reason not foreseen
    here, what it had written goes back and the line waits.
19. **By the desk's own commands**, with the line's moment as "now". The due date
    counts from it, and a fine from the return's.
20. **A fact beats a rule.** The person has already left with the book. A debt, a
    limit, or an expired card does not refuse the line: the loan is recorded, and
    each rule it went past is written on the line. So is a payment method that the
    library requires, since no file states one.
21. **Only a contradiction waits for a person:**

    | # | Situation | What the person can do |
    |---|---|---|
    | a | Card unknown | Give the right one, or discard with a reason |
    | b | Barcode unknown | The same |
    | c | The Item was lent, or its loan renewed, after the line's moment | Discard, or first settle the loan at the desk |
    | d | The Item is set aside for somebody else, or on its way to them | Apply it: the hold goes back to the queue, as in Koha |
    | e | A payment of more than is owed | Apply it: it pays all that is owed. With nothing owed, it goes on waiting |
    | f | A payment equal to another of the same file | Apply it (item 4) |
    | g | A moment in the future | Discard, and send the file with the right moment |
    | h | A moment older than the library takes (30 days at first, item 36) | Apply it |
    | i | For a checkout, the Item is on the shelf but passed a desk or an inventory after the line's moment | Apply it |
    | j | The same patron already has the Item (item 23) | Discard |
    | k | A payment, when the library takes none from a file (item 36) | Record it on the account, and discard |

    A line that waits is looked at again whole each time a person decides, so
    accepting one reason never hides another. Somebody merely in the queue for the
    title is a rule of the desk (item 20), not a contradiction.
22. **Lent to somebody else before the line's moment:** that loan is returned at
    the line's moment and the new one is recorded, as in Koha. The History of that
    patron shows the return, and not who took the Item.
23. **Already lent to the same patron** since before the line's moment: Koha renews
    the loan, and charges the fine of an overdue one. The line is a checkout and
    not a renewal, so it waits, showing the loan, unless the loan began at that very
    moment, when it is the same act and the line is already applied.
24. **A return of an Item not on loan** is recorded as seen, and goes on to holds
    and transfers. When the library has seen the Item since, nothing is left to do,
    and the line is already applied. **Of an Item somebody waits for:** the hold is
    filled now, and not at the line's moment, when the library fills holds at the
    check-in ([check-in](check-in.md)); else it stays in the queue and the Item
    shows among the holds to pull.
25. **Nothing leaves the list without an end:** applied, already applied, or
    discarded, with who and when, and why when discarded.
26. **Personal data** ([LGPD](lgpd.md)). The card stays only while the line has not
    been applied: then the line names the patron by number, as a loan does. The
    audit log never has the card nor the lines of a file. Once the loan has ended,
    the line and its log entry lose the patron with the other lines of the loan (items 35 to 37
    there); a payment stays with the account. Erasing a patron takes them, and
    their card, off every line. After 365 days a settled line loses what is left of
    the card and its identity, which is a hash: by then the same line sent again is
    too old to apply without a person.

## 4. Module, screens, and choices (pull request 3)

27. **The module** `offline` starts off ([modules](../operations/modules.md)). While
    it is off, its addresses, its line in the Circulation hub, its two choices, its
    permission in the staff profiles, the mark on the loan, and its field of the
    reports are not there. What it recorded stays in the History, since it happened.
    It is **not switched off while a line has no end** (item 25): the refusal says how
    many wait for a person and how many were not looked at, with the way to them.
28. **The permission** `offline_operations`, "send and decide offline operations", is
    asked for by the three commands and by every page. It covers the loans, returns,
    and payments that a file brings, as in Koha, where
    `circulate.circulate_remaining_permissions` covers them. The migration gives it to
    every account and profile that has the desk exceptions, which was the permission
    asked for before it; the switch from Koha gives it to who has Koha's.
29. **Sending** (`/equipe/circulacao/offline`, in the Circulation hub). The person picks
    the branch where the desk was, among those where the account works, and the file.
    **Nothing is written before the preview is confirmed.** The preview says how many
    checkouts, returns, and payments were read, with the sum of the payments, the first
    and the last moment, and each line that could not be read, with its number and what is
    wrong. The server keeps the file read only in memory, for the account that sent it,
    for 30 minutes and for the last 8 files; after that, or after a restart, the file is
    sent again.
30. **Applying** goes on in the server whether or not the browser waits. The page of the
    file shows how far it is, and offers to go on when it stopped halfway.
31. **The page of a file** (`/equipe/circulacao/offline/arquivos/{n}`) is its History:
    who sent it, when, from which branch, how many lines were new, already there, or not
    read, and each of its new lines with what became of it, the rules it went past
    (item 20), and why it was discarded, by whom, and when.
32. **What waits** is on the first page, by the branch where it was done, as the other
    work lists are ([staff profiles](../operations/staff-profiles.md), item 42c): an
    account that does not see every branch gets the lines, the files, and the applying of
    its own. They come oldest moment first, 50 a page, with the total,
    and its count is in the hub under "Pending". Each line opens its own page
    (`/equipe/circulacao/offline/linhas/{n}`), which says what the desk wrote, why it
    waits, and **what the library knows now**: whose card it is, which book has the
    barcode, who has it and since when, for whom it is set aside, and how much is owed.
    From there the person applies it, correcting the card or the barcode and ticking
    each reason that may be accepted, or discards it with a reason. The page then goes to
    the next line of that branch that waits. A patron whom the account does not see
    ([staff profiles](../operations/staff-profiles.md), item 42b) has their branch in
    the place of the name.
33. **The spreadsheet to fill in** is handed out on the first page: an `.xlsx` with the
    four columns in the language of the interface, every cell as text, so that a barcode
    keeps its zeros. It has no list of patrons (item 38).
34. **The loan on the patron record** says "made without the server, sent on…".
35. **The reports of loans** have the field "Made without the server". A report that already uses it
    goes on working with the module off.
36. **Choices of the library**, in the group "Offline operations"
    ([policy choices](../operations/policy-choices.md)): `circulation.offline.offline_oldest_days`,
    how old a line may be before it waits (30; from 0 to 365, as the identity is kept no
    longer than that, item 26), and `circulation.offline.offline_payments`, whether a file may
    bring payments (yes). With "no", a payment waits, for a person to record it on the
    account or to discard it. It never disappears. Koha has no preference for either.
37. **The switch from Koha** brings nothing, and never switches the module on. The report
    says how many lines wait in `pending_offline_operations` and asks for them to be
    processed there first.
38. **No list of patrons goes out.** Koha exports every patron, with name, address, and
    date of birth, to the desk tool. That is left out, for privacy. OPAC, API, and SIP2
    gain nothing, and [SIP2](sip2.md) goes on refusing offline transactions (item 29
    there).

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
- `elzevir-store`, `tests/offline.rs`: the cases of section 5 by the queue, read from
  the recording, with the due dates compared one by one; the 200 lines of the card's
  criterion; each reason of item 21 and what accepting it does; the rules passed; the
  History; and what erasing and the daily run leave.
- `elzevir-app`, `offline_file`: both files, both languages, the faults of a line,
  the refusals of a file, the limits, and two properties: a file cut at any byte
  invents no line, and no bytes stop the reader. The spreadsheet to fill in is read back.
- `elzevir`, `tests/offline_pages.rs`: on the running server, the module off and on; a
  file refused, read, confirmed twice, and sent again; a line corrected, accepted, and
  discarded; a line already decided; and the module that is not switched off meanwhile.
- `elzevir`, `tests/modules.rs`: the addresses and the commands of the module, and what
  the other pages say of it, on and off.
- `e2e/offline.mjs`: the desk's whole way by keyboard, in Chromium and Firefox.
- `fuzz/fuzz_targets/offline_file.rs`: the reader against arbitrary bytes.
- `desktop/src/journal`: the file cut at every byte, records damaged, moved, or missing, the
  key lost, no keychain, a later version, and a second window. The keychain itself is
  checked by hand on each system. `sample.koc`, which it writes, is read by the test of
  `offline_file`.
- `e2e/desktop-desk.mjs`: the screen by keyboard, in Chromium and Firefox, with the
  commands of the window played by the script.
- `elzevir`, `tests/offline_pages.rs`: ten operations of the window, received only after they
  were confirmed.

## 7. Without the server, in the desktop window (`H-03`)

The [desktop window](../operations/desktop-app.md) records what the desk does while no
server answers, and hands it in by the road of sections 1 to 4. It is written in Rust in
`desktop/`, and is not a copy of Koha's desk tool, which is another program to install and
keeps every patron on the computer (item 38). It comes in three parts: the journal (items
39 to 46), the screen (items 47 to 54), and the sending (items 55 to 60).

39. **What is recorded.** The three acts of item 1, with the limits of items 13 and 16, and
    the moment by the clock of this computer, to the second. The window has no list of
    patrons or of Items, so it does not know whether a card or a barcode exists: it says
    that the act was **recorded**, never that the Item was lent.
40. **The same act twice in the same second** is one reading of the barcode that arrived
    twice, and is recorded once. The screen says that it was already there.
41. **The journal** is one file in the data folder of the window
    (`%LOCALAPPDATA%` on Windows), outside the library's own data, so that no backup takes
    it. It only grows: an act is one record at its end, and undoing it is another. The act
    counts as recorded only once the disk has it.
42. **Nobody else reads it.** Each record is encrypted (XChaCha20-Poly1305) with a random
    key that is in no file: it is in the keychain of the system, which is the Windows
    Credential Manager, the macOS Keychain, or the Secret Service on Linux. The file taken
    to another computer, or opened by another account of this one, says how many records it
    has and nothing else. Each record is bound to its journal and to its place, so one that
    was changed, moved, or copied does not open. Each new journal has a new key.
43. **Without a keychain nothing is recorded**, neither in clear nor with a key beside the
    file. The window says so before the first act, with what the system answered, and points
    to the spreadsheet (item 33).
44. **A power cut** at any byte loses no act that the screen said was recorded, invents
    none, and leaves a journal that goes on.
45. **Nothing is erased for being unreadable.** A record that does not open is counted, and
    the others are read. When the key is gone, or a later version wrote the file, the person
    may put the file beside, under another name, and begin another.
46. **One window at a time** has the journal, and it holds 10,000 acts, which is what one
    sending takes (item 16).
47. **The way in.** While no server answers, the bar of the window offers "Work without the
    server". Once this computer holds operations, the button stays, server or not, as
    "Operations without the server". `F12` leaves. A server that comes back while somebody is
    at this screen does not take them out of it.
48. **By barcode and by keyboard.** `F2` is a checkout, `F3` a return, `F4` a payment, and
    each starts with empty fields and the focus on the first. In a checkout the card stays
    for the next Item, and `F2` begins with another patron. `Enter`, which a scanner sends,
    goes from the card to the next field and then records.
49. **No scan is lost.** The field is empty and ready before the disk answers, and acts are
    written one by one in the order they were read. What was recorded is said in the result
    line. **What was not stays on the screen**, with the reason, until somebody dismisses it.
50. **The list** has the newest first, with the total, and every act can be undone.
51. **What the screen says it does not know:** blocks, limits, and holds are looked at by
    the server, when it receives the operations.
52. **Saving the file.** Everything recorded goes into a `.koc` (item 7) in the download
    folder, or in the person's own when the system has none, under a new name, to be sent by item 29. It serves the desk whose server is on
    another computer. The file has card numbers in clear, which the screen says.
53. **Erasing.** Only what went into a file can be erased, and only after the person answers
    that the server received it. What was recorded afterwards stays. Undoing an act that went
    into a file asks for another file. Sending an operation twice repeats nothing (item 3),
    so in doubt it is not erased.
54. **With nothing left**, the journal and its key are erased. If it had records that do not
    open, a copy is put beside first (item 45).
55. **Sending.** With a server, "Send to the server" hands the journal in by the road of any
    other file: the window uploads the `.koc` with the session of the person signed in to
    its staff interface, and shows the preview of item 29, where **the person confirms**.
    Without a session, it shows the sign-in first. Where the account works at more than one
    branch, it asks where the desk was. Nothing is sent by itself.
56. **What the window asks.** `GET /equipe/circulacao/offline/janela`, with the permission of
    item 28, answers what the form needs, the branches of the account, and whether the
    library has the file with a given digest. It writes nothing.
57. **Leaving this computer.** When the page of a received file opens in the window, the window
    asks the server whether it has the file of this journal, by its digest, and only a yes
    erases it. What was recorded after the file was made stays. If the window closes before
    that, the next sending asks first, erases what was received, and sends nothing twice.
58. **The session** goes from the web view to the window's own program, for the server of
    this window only, without a proxy and without following a redirect elsewhere. The bar
    never sees it, and the web view still has no way to call the window.
59. **Refusals** say that the operations are still on this computer: the server does not
    answer, the module is off, the account lacks the permission, or it works at no branch.
60. **Left out for now:** the list of blocked card numbers that a library could send ahead
    (ADR 0041, item 7). The desk would lend all the same when the person has already left,
    and the server writes the rule on the line (item 20).
