# Cash register

> Status: evolution roadmap card `W7-02`, under
> [ADR 0043](../../adr/0043-cash-sessions-and-anonymous-sales.md). Pull request 1
> (items 1 to 30) brings the registers, the sessions, the movements, the count, and
> the link of each account line with its session, with no screen yet. Pull request 2
> brings the module, its permissions, its choices, and the desk's screens (items 31
> to 38). Pull request 3 brings the screens of the count, the printed summary, and
> the History (items 39 to 42). Pull request 4 brings the report and the switch from
> Koha (items 43 to 46). The card closes at N3 for the sum and at N2, awaiting N4, for
> the rest.

A library that takes money at the desk needs to know, at the end of the day, whether
the drawer has what it should. A **register** is a drawer. A **session** is one use of
it, from the money put in at the start to the count at the end.

## 1. The register

1. A register belongs to a branch and has a **name** of 1 to 100 characters, unique in
   its branch whatever the case of the letters A to Z, a **description** of at most 500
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
30. **Two differences**, both written in [known deviations](../../known-deviations.md)
    with the pull request that lets a library use the register:
    - Koha's void belongs to no register, so its cash-up still counts a payment that was
      voided five minutes later. Here the void takes it out.
    - Koha separates its cash-ups by the clock, with "later than". A payment in the same
      second as the cash-up, after it, enters neither the one before nor the one after,
      though the summary read back later shows it. Here it is in one session.

## 7. What the next pull requests bring

31. **The module** `cash` ([modules](../operations/modules.md)), off at first. It is not
    switched off while a session takes money or waits for its reason.
32. **Permissions:** to operate the register (open, count, move money); to close a session
    that somebody else opened; to keep the registers. Taking a payment asks only what it
    asks today.
33. **A second person.** The library may choose the largest difference that the person who
    counted closes alone. Above it, somebody else with the permission to close others'
    sessions gives the reason. With nothing chosen there is no limit, since a small library
    may have one person at the desk.
34. **Requiring a session** for every payment, and not only in cash (Koha:
    `RequireCashRegister`), a choice, off at first.
35. **Which register.** The payment form says at which register the money enters: the one
    the person last used in that session of the staff interface, or the default of the
    branch, or its only one.
36. **The day's page** of the register: open, put in and take out, count.
37. **The registers' page**, in Administration.
38. **The method of a payout**, asked for when a refund is handed to the patron, and the
    mark of cash in the list of methods.
39. **The count and the closing**, with the difference shown after the count.
40. **The printed summary** of a session: by method, by kind of charge, the movements, the
    counts, and the difference, with no name of a patron, and the words that it is not a
    fiscal document.
41. **The sessions of before**, by register.
42. **The History** of a register and of a session.
43. **The report** of what was received, by session.
44. **From Koha:** the registers; each cash-up as a closed session marked "not counted",
    because Koha never asked; and the register of each account line.
45. The preferences `UseCashRegisters` and `RequireCashRegister`.
46. A SIP2 terminal that takes money has a register of its own once the server answers the
    message of payment (`37`, card `W4-16`).

## 8. Origin in Koha

- `Koha::Cash::Register` (`outstanding_accountlines`, `add_cashup`, `make_default`),
  `Koha::Cash::Register::Cashup::summary`.
- `Koha::Account::pay` and `Koha::Account::Line::payout` (`RegisterRequired`),
  `Koha::Account::Line::void`.
- `admin/cash_registers.pl`, `pos/register.pl`, `pos/registers.pl`.
- Tests: `t/db_dependent/Koha/Cash/Register.t`, `Register/Cashup.t`.

## 9. Edge cases

1. A session with no line: the float is what is expected.
2. More taken out than there should be: accepted, because the person has the money in hand
   and the register may be the one that is wrong. The expected amount may go below zero.
3. A method marked as cash, used, then marked as not cash: the lines of before stay in the
   drawer.
4. The payment voided after its session was closed, with no session open: refused when it
   was in the drawer.
5. A refund of a payment made in a closed session: its payout belongs to today's session.
6. Two people opening the same register at once: one opens, and the other reads who did.
7. Two people counting at once: the second is refused and reads the first count.

## 10. Out of scope

Sale to nobody and articles (`W7-03`), the fiscal document, card machines, payment by the
internet, and change given back as credit.
