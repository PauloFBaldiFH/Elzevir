# Cash register

> Status: evolution roadmap card `W7-02`, under
> [ADR 0043](../../adr/0043-cash-sessions-and-anonymous-sales.md). Pull request 1
> (#2043, items 1 to 30) brought the registers, the sessions, the movements, the
> count, and the link of each account line with its session. Pull request 2 brings the
> module, its permissions, its choices, and the screens of the day, with the count and
> the closing (items 31 to 39). Pull request 3 brings the printed summary, the past
> sessions, and the History (items 40 to 42). Pull request 4 brings the report and the
> switch from Koha (items 43 to 46). Pull request 5 brings the numbering of receipts and
> the receipt that opens by itself (item 47). The card closes at N3 for the sum and at
> N2, awaiting N4, for the rest.

A library that takes money at the desk needs to know, at the end of the day, whether
the drawer has what it should. A **register** is a drawer. A **session** is one use of
it, from the money put in at the start to the count at the end.

## 1. The register

1. A register belongs to a branch and has a **name** of 1 to 100 characters, unique in
   its branch ([names](../interface/names.md), item 3), a **description** of at most 500
   characters, and the **float**: the change it usually starts with, zero or more.
2. A branch has at most one **default** register. Making another the default takes the
   mark from the one before.
3. A register is **archived**, not deleted, and may come back. An archived register
   opens no session and is no default. One with money still being taken is not
   archived: the refusal says who opened it and when.
4. The branch of a register does not change. Its past sessions are of that desk, and
   moving it would move them (Koha lets it change). To move a drawer, archive it and
   add one at the other branch.
5. A change made over an older version of the register is refused.

## 2. The session

6. **Opening** a session states how much is in the drawer. The form starts at the
   register's float, and what is written is what the person says is there.
7. A register has at most one session **taking money**. Opening a second is refused,
   naming who opened the first and when.
8. **Counting** ends the taking of money: whoever is closing says how much is in the
   drawer. The count is written with who and when, and from then on nothing else enters
   the session.
9. **What is expected** is worked out only after the count, and only then is it shown:
   before that, the screens say that it is shown after the count. So the number is a
   count and not a copy.
10. **When the two agree**, the count closes the session. **When they do not**, the
    session waits: somebody counts again, or gives the **reason** for the difference, of
    1 to 500 characters, which closes it.
11. Every count stays, in order, so a second one does not hide the first. The last one is
    the one that counts. A count sent over a page that did not show the last one is
    refused.
12. A session that waits for a reason does not hold the desk: the register may open the
    next one.
13. **A closed session does not change.** Its expected amount, its count, and its
    difference are kept as they were.

## 3. What belongs to a session

14. **An account line that moves money belongs to the session its register had open when
    it was written**, by number and never by the clock. Three kinds do: a payment, the
    payout of a refund handed to the patron, and the void of a payment that belonged to a
    session.
15. What moves no money belongs to none: a write-off, a discount, a replacement, a
    compensation, a manual charge or credit, and a refund left as credit.
16. **In the drawer or not.** A payment method says whether it is cash. A line received
    by a method that is cash enters what is expected in the drawer; a line of another
    method (card, Pix) is added up apart. The line keeps what the method said that day, so
    changing or removing a method changes no session.
17. **A line that does not state its method counts as cash.** Many libraries keep no list
    of methods, and there every payment is money in the drawer. The summary shows these
    lines apart from the methods, and a library that wants none of them requires the
    method ([account](account.md), item 54).
18. **A void** goes to the session of the payment while that one still takes money. After
    that, it goes to the session open now at the register where it is made, since a closed
    session does not change. It is in the drawer when the payment was.
18a. **A payout for which no money left** ([account](account.md), item 48a) leaves its
    session while that one still takes money: it moved none (item 15), so it is not in what
    is expected nor in what was given back. A session already counted keeps it. The count
    found the money there, and its difference and reason say so; no session of today takes
    anything, since no money moves today, and none needs to be open.
19. The link is kept beside the line, in `cash_session_lines`, and nothing in the line, in
    its movements, or in what the patron owes changes because of it.
20. A payment sent twice from the same form ([account](account.md), item 37) is one line,
    so it is once in the session.
21. **At the very instant of closing.** The writer takes one command after the other. A
    payment before the count is in that session. One after it is in the next session, or
    is refused as item 24 says; it is never in both nor in neither.

## 4. Money in and out

22. A **movement** puts money in the drawer or takes it out with no patron: change
    brought from the safe, money taken to the bank. It has an amount above zero, which
    way it goes, and a reason of 1 to 500 characters. It is written once however many
    times its form is sent.
23. A movement is not changed or deleted. A wrong one is put right by another the other
    way, with its reason.

## 5. When there is no session

24. **Money in cash needs an open session.** A payment or a payout by a method that is
    cash, at a register with no session or at no register, is refused, and nothing is
    recorded. Koha: `RegisterRequired`, for the methods `CASH` and `SIP00`. A void of a
    cash payment that belonged to a session follows the same rule.
25. **Any other method passes** without one, unless the library requires it (item 34), and
    so does a payment that does not state its method, as in Koha. Such a line belongs to
    no session.
26. None of this holds while the module is off: no line looks for a session.
27. A payment made while the server was out ([offline circulation](offline.md)) was put in
    a drawer that nobody can name now. It belongs to no session and is never refused for
    that.

## 6. The sum

28. The expected amount is the float, minus the sum of the lines in the drawer as the
    account keeps them (a payment below zero, a payout or a void above), plus what was put
    in, minus what was taken out. It is a sum of whole cents, so its order does not matter.
29. **Parity with Koha** is of the sum of the lines at the register: on the same day of
    payments and a refund, the lines of the session add up to what `add_cashup` writes
    (`koha-cash-register-oracle.tsv`).
30. **Two differences**, written as DEV-0041 and DEV-0040 in
    [known deviations](../../known-deviations.md):
    - Koha's void belongs to no register, so its cash-up still counts a payment that was
      voided five minutes later. Here the void takes it out.
    - Koha separates its cash-ups by the clock, with "later than". A payment in the same
      second as the cash-up, after it, enters neither the one before nor the one after,
      though the summary read back later shows it. Here it is in one session.

## 7. The module and its screens

31. **The module** `cash` ([modules](../operations/modules.md), section 2) starts off.
    While it is off its addresses, its permissions, and its choices are not there, no
    payment asks for a register, and no line looks for a session. It is not switched off
    while a session takes money or waits for its reason: the refusal says how many of
    each there are and links to them.
32. **Three permissions** ([staff profiles](../operations/staff-profiles.md), item 43o):
    to operate the register (`cash_sessions`: open, count, move money), to close what
    somebody else opened (`close_cash_of_others`), and to keep the list of registers
    (`cash_registers`). Taking a payment asks only what it asks today. An account that
    lacks the second and counts a session of somebody else is told who opened it, when,
    and whom to ask.
33. **A second person.** `circulation.cash.difference_closed_alone`
    ([policy choices](../operations/policy-choices.md), item 86) is the largest
    difference, missing or too much, that the person who counted closes alone. Above it,
    somebody else who may close others' sessions gives the reason. With nothing chosen
    there is no limit, since a small library may have one person at the desk. The refusal
    states the difference, the limit, and where the limit comes from.
34. **Requiring a session** for every payment, and not only in cash, is
    `circulation.cash.require_cash_session` (item 87 there; Koha:
    `RequireCashRegister`), off at first.
35. **Which register.** On the patron's record, beside the account, a field says at which
    register of the desk the money enters: the one the person last chose at that branch
    in the same session of the staff interface, or else the default of the branch, or
    else its only one. With several, no default, and none chosen before, the field starts
    at "Choose the register", so that no money goes into a drawer by guess. Each name
    says whether the register is open. The field goes with a payment and with a void. A
    branch with no register shows no field. The last register chosen is kept in memory
    only.
36. **The day's page.** `GET /equipe/circulacao/caixa`, in the Circulation hub, lists the
    registers of a branch the account works at, each with its state, who opened it and
    when, and the counts that wait for a reason, which the hub counts too. The page of a
    register opens it (the form starts at the usual change), records money put in and
    taken out, and counts. Until the count, it says that what is expected is shown after
    it, and shows no total.
37. **The registers' page**, `/equipe/admin/caixas`, adds a register to a branch, changes
    its name, description, and usual change, makes it the default, archives it, and
    brings it back. A change refused comes back with what was typed, and what is saved
    now is written below it.
38. **A refund handed to the patron** asks by which method the money is given back and
    from which register. In the list of payment methods, each says whether it is cash and
    may be marked or unmarked, while the module is on. Koha's `CASH` is marked from the
    start.
39. **The count and the closing.** The count leads to the page of the session, which says
    whether it agrees and shows what is expected, the difference, what was received and
    given back by each method, the movements, and every count. While a reason is owed, it
    offers a second count and the reason. A form sent over a page that did not show the
    last count is refused and keeps what was typed.

40. **The printed summary.** `GET /equipe/circulacao/caixa/sessoes/{session}/resumo`, linked
    from the page of a session that was counted, is that page made for paper: the branch,
    who opened and who closed, the count, what was expected, the difference and its reason,
    what came in and went back by method and by **kind of charge**, the movements, and the
    counts. It names no patron and says that it is not a fiscal document.
    - While the session takes money there is no summary, because it would say what the
      count should find. Its address goes back to the session's page and says why.
    - A payment is divided among the charges it paid when it was received, so what happens
      to the account later changes no closed session. A void takes back that same division.
      A payout is of the charge that was refunded. Money that paid no charge has its own
      line. By method or by kind of charge, the totals are the same.
    - Koha: `Koha::Cash::Register::Cashup::summary`, which divides by the movements the
      account has when the summary is read.
41. **The uses of before.** `GET /equipe/circulacao/caixa/{register}/usos` lists the
    sessions of a register, the latest first, 50 a page with the total: when each was
    opened and closed and by whom, the count, and the difference. The page of the register
    leads there, and so does the list of registers in Administration, archived ones too.
42. **The History** ([history](../catalog/history.md)) of a register
    (`/equipe/circulacao/caixa/{register}/historico`) says how it was added, changed,
    archived, and opened. That of a session
    (`/equipe/circulacao/caixa/sessoes/{session}/historico`) says how it was opened, each
    movement with its amount and reason, each count, and the reason of the difference. The
    payments are on the History of each account line, because these pages name no patron.
    Both are for who works at the register's branch with `cash_sessions`. They are not among
    the recent records of the hub, which does not ask the branch.

## 8. The report and the switch from Koha

43. **The report** "Received by use of the cash register"
    ([reports](../operations/reports.md), items 9h to 9j) has a line for each use that
    stopped taking money in the period, at the branches the account works at: the day of
    the first count, what was received in the drawer and by other methods, what was handed
    back, what was expected, the last count, and what was missing or too much. A register
    still open is not in it, because it would say what the count should find. It is for
    who operates the register, and is not there while the module is off.
44. **From Koha** ([switch](../migration/koha-circulation.md)). Nothing is found by a key of
    Koha's: a register is known by its branch and name, and a session by its register and
    the moment it closed, so a second run adds nothing.
    - **The registers** (`cash_registers`): name, description, branch, whether it is the
      default, the usual change, and whether it is archived. One of a branch that did not
      come is left out and counted.
    - **Each cash-up** (`cash_register_actions` of code `CASHUP`) becomes a closed session
      marked "not counted", because Koha never asked for a count: it has no count and no
      difference, and what is expected is the amount Koha wrote. It starts where the
      cash-up before it ended, or at the first line of the register, with no change stated.
      Who made it comes when that person has a staff account here.
    - **Each account line** with a `register_id` belongs to the first cash-up at or after
      it, as `Cashup::summary` reads it, and is in the drawer when its method is cash or is
      not stated. The line itself does not change.
    - **The money since the last cash-up** is still in the drawer. When the library used
      the registers and one that is not archived has such lines, it comes with an open
      session that holds them and starts with the usual change, so the first count at the
      desk finds them. Otherwise these lines belong to no session, and the report counts
      them.
    - A void has no register in Koha. That of a payment at a register made since the last
      cash-up enters the open session with it, so the count does not look for money that
      was given back. Those of before are in no session: the amount Koha wrote had not
      taken them out ([DEV-0041](../../known-deviations.md)).
    - A cash-up came from Koha, so its page and its line in the list say "closed in Koha,
      not counted" and "written by Koha, with every payment method", and never "expected in
      the drawer", because Koha adds up the cards too.
    - A sale to nobody comes with its money, as [sales](sales.md), item 24, says. The switch
      counts the lines of one that cannot come, and says how much they left in a drawer that
      comes open.
45. **`UseCashRegisters`** switches this module on when the library had it on.
    `RequireCashRegister` is the choice of item 34, which the switch saves already.
    The methods Koha treats as cash (`CASH` and `SIP00`) arrive marked as cash.
46. A SIP2 terminal that takes money (message `37`, [SIP2](sip2.md), item 32a) has a
    register of its own once a terminal is a record of the library (`W4-16`, part 4). Until
    then it says none, so while this module is on a payment in cash at a terminal is
    refused, as Koha refuses one by a terminal account with no register, and one by card
    passes and belongs to no session.

### The number of a receipt

47. The number of a receipt by year or by branch (`AutoCreditNumber`) and the receipt that
    is printed by itself after a payment (`FinePaymentAutoPopup`) are choices of receiving
    payment, with this module on or off: [receipts](receipts.md), items 7 to 13.

## 9. Origin in Koha

- `Koha::Cash::Register` (`outstanding_accountlines`, `add_cashup`, `make_default`),
  `Koha::Cash::Register::Cashup::summary`.
- `Koha::Account::pay` and `Koha::Account::Line::payout` (`RegisterRequired`),
  `Koha::Account::Line::void`.
- `admin/cash_registers.pl`, `pos/register.pl`, `pos/registers.pl`.
- `reports/cash_register_stats.pl`, for item 43.
- Tests: `t/db_dependent/Koha/Cash/Register.t`, `Register/Cashup.t`.

## 10. Edge cases

1. A session with no line: the float is what is expected.
2. More taken out than there should be: accepted, because the person has the money in hand
   and the register may be the one that is wrong. The expected amount may go below zero.
3. A method marked as cash, used, then marked as not cash: the lines of before stay in the
   drawer.
4. The payment voided after its session was closed, with no session open: refused when it
   was in the drawer.
5. A refund of a payment made in a closed session: its payout belongs to today's session.
5a. A refund typed by mistake, voided before the count: the count agrees with the money that
   never left. Voided after it: the difference of that day stays, with its reason, and the
   patron owes nothing.
6. Two people opening the same register at once: one opens, and the other reads who did.
7. Two people counting at once: the second is refused and reads the first count.
8. Two cash-ups of Koha in the same second close the same lines: they come as one, with
   both amounts.
9. A payment in the same second as a cash-up is in the session of that cash-up, whose
   amount may not have it ([DEV-0040](../../known-deviations.md)): the lines then add up to
   more than what Koha wrote.
10. A library that stopped using the registers (`UseCashRegisters` off) gets them with their
    cash-ups. The lines since the last one belong to no session, and the module stays off.

## 11. Out of scope

Sale to nobody and articles, which are in [sales](sales.md), the fiscal document, card machines, payment by the
internet, and change given back as credit.
