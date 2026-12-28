# Discharge: the statement that a patron owes nothing (v0)

> Status: v0, evolution roadmap item `Q-01` ([doc 03](../../architecture/03-reconstruction-strategy.md#discharge-and-evolution-wave-6-items-reopened-from-block-b)), decisions E9 and F-15 of the v7.5 audit. Based on Koha 26.05.06. Base: [patrons](patrons.md), [account](account.md), [suspension](suspension.md), [holds](holds.md), [receipts](receipts.md), [LGPD](lgpd.md). Part 1, delivered: the recording on the oracle and the conditions, in the domain (items 1 to 6). Part 2, delivered: the record of a statement, "on the date" and its paper (items 7 to 11a, and 26 for what is issued). Part 3, delivered: "closing" and the reversal (items 12 to 19). Part 4, delivered: the request, its answer, the code and the public page (items 20 to 23b). Part 5, delivered: a class at once, and the switch from Koha (items 24 to 25a). Criterion: **a patron with a loan is refused with the title still out; after the return, "on the date" is issued and they go on borrowing; "closing" cancels two holds, restricts the record and ends the enrolment, all or nothing; the code is confirmed on the public page and an invented one is not; a class of 40 gives 37 statements and lists 3 with the reason; the History shows request, issue and reversal**.

A student who enrols again, renews a grant or graduates is asked for a paper from the library saying that they owe nothing (in Brazil, the "nada consta"). Koha has one kind, which also closes the patron's record. Two different needs hide in it, so Elzevir has two kinds:

| Kind | When | Does the patron go on using the library? |
|---|---|---|
| **On the date** | enrolling again, renewing a grant, an administrative process | yes: nothing else changes |
| **Closing** | graduation, transfer, leaving | no: the holds are cancelled, the record is restricted and the enrolment ends |

## 1. Behavior

### The conditions (part 1)

1. **Two conditions, the same for both kinds**: no loan in progress and no debt (Koha: `can_be_discharged`). Whatever stops the statement is told together, never only the first: how many loans, and how much is owed.
2. **A loan in progress** is any loan not returned, a consultation in the library (on-site checkout) included, overdue or not. A claim that the book was already returned does not end the loan ([return claims](return-claims.md), item 2), so it stops the statement too.
3. **The debt** is what the outstanding debits add up to, from the first cent. It is read by the function that already says what a patron owes ([account](account.md), item 8), never added up here.
4. **A credit does not pay a debt by itself.** A patron who owes 0.01 and has 5.00 of unused credit is refused until the credit is applied, as in Koha. The refusal says that there is credit and leads to the account, where one gesture applies it. A credit with no debt stops nothing.
5. **What does not stop it.** The debt and the loans of a dependent, for their guarantor; the patron's own holds, queued, in transit or waiting; a restriction, of any origin; an enrolment already ended. Koha looks at none of them. The page tells the staff about them before issuing: the family's debt, the holds, the restriction and the credit are warnings.
6. The conditions are checked when the patron asks and **again when the statement is issued**, inside the command that writes it. A patron who asks, and borrows before the library answers, is refused at the issue.

### Issuing "on the date" (part 2)

7. The statement keeps the patron, the kind, the moment it was issued, the account that issued it, the branch, and its code (item 20). It changes nothing else: the patron goes on borrowing and holding.
8. A patron may have any number of statements "on the date", each true for its own day.
9. **The paper** is composed by the engine of the [receipts](receipts.md), from a template the library may change, with a text of its own: the library, the patron's name, the masked ID number, the kind, the day and the code. A statement printed again says the same day. How long it is worth is for whoever receives it to say, so there is no term to set; a library that wants to print one writes it in its text. To change the paper, the library copies `crates/elzevir-print/templates/discharges.typ` into the data directory and names the copy in `elzevir.toml`:

   ```toml
   [printing]
   discharges = "modelos/nada-consta.typ"
   ```

   The template receives in `sys.inputs.data` the `paper`: `title`, `branch`, `lines` (the statement in the library's language, whoever prints it, one paragraph each), `id_number`, `code` and `check`, where the code is checked (each with its label, or none), and, for a text of the library's own, `patron`, `day` and `kind` (`on_date` or `closing`). The rules of labels apply: no files, packages or date, and only Typst's fonts. Printing is logged as an opening of the record.
10. **Issuing asks for a permission of its own**, `issue_discharges` (Koha: `edit_borrowers`), together with the desk, which opens the record. That work did not exist, so nobody gets it on update ([staff profiles](../operations/staff-profiles.md), item 43l). Whoever operates the desk may record a request in the patron's name (item 21). What an account sees of patrons of other branches is in [staff profiles](../operations/staff-profiles.md), item 42c.
11. The library turns statements on with the choice `circulation.discharges.use_discharge` (Koha: `useDischarge`, off), under Administration, Policy choices, Discharge. While off, the record does not lead to the page and nothing is issued, and those already issued are still printed, confirmed and reversed; the page, opened by its address, says who turns them on.
11a. **The page** is `/equipe/leitores/{id}/quitacao`, reached from the Registration section of the record by whoever operates the desk; issuing, declining and reversing show only to whoever may (items 10 and 17). Whoever only operates the desk records a request there instead. It shows what stops the statement, each thing with where to solve it: the titles on loan with their due dates, and the debt, with the credit that may pay it. When nothing stops it, it shows the warnings of item 5, the button that issues "on the date" and, apart, the closing, with what it changes on this record (how many holds, the restriction, the end of the enrolment) and a box to check that the patron is leaving; without the box nothing is closed. Below are the statements issued, the newest first, with the day, the branch, who issued it, the code and the link that prints it.

### "Closing" (part 3)

12. One command does everything or nothing: it checks the conditions, cancels every hold of the patron, restricts the record without an end, ends the enrolment, and writes the statement.
13. **The holds** end cancelled, whatever their state, and nobody is sent a notice (Koha cancels them with no reason). An Item already set aside stays on the hold shelf and enters the list of what to collect, as after any other cancellation ([holds](holds.md), item 35).
14. **The restriction** holds until the statement is reversed (Koha: type `DISCHARGE`, no expiration). It stands beside any other restriction, which is left as it is. It is stored among the ones the staff place, and its statement names it; the desk, the patron's account and the API (`kind` `closing`) say that the record was closed. It is not lifted by itself: "Lift" leads to the reversal, so that the statement and the record never disagree.
15. **The enrolment** ends on the day of the statement; one that had already ended keeps its day. Koha leaves the enrolment as it was. Ending it here makes the retention period of the library count from the closing ([LGPD](lgpd.md), item 14). A closed record is not among the enrolments ending, and gets no notice to renew.
16. A patron whose closing is in force cannot be issued another statement: the page shows the one there is.

### Reversing (part 3)

17. A statement issued by mistake, or of a patron who came back, is reversed with a reason (1 to 500 characters) and a permission of its own, `reverse_discharges` (Koha: `edit_borrowers`), which nobody gets on update ([staff profiles](../operations/staff-profiles.md), item 43m). Its code is no longer confirmed, and it is no longer printed; it stays in the list with the day, the author and the reason. Reversing works also while the library does not issue statements (item 11).
18. Reversing a closing takes its restriction off and gives back the end of the enrolment it changed, unless the enrolment was renewed since or, after a merge, another closing still holds. **The cancelled holds do not come back**, and the page says so before. The conditions are not checked: a patron who has a new loan may have the closing reversed.
19. Two desks reversing the same statement, or closing the same record, at once: the second is refused, with the day and the account of the first.

### The request, the code and the public page (part 4)

20. **The code** is long and random, 80 bits or more, written in groups, without letters that look like digits. It says nothing of the patron or of the order of the statements. The paper says where anyone may check it: the address of the public page when the installation has a public address (`public_address`), and otherwise only the page's name on the library's site.
21. **Asking.** On their account, at `/conta/nada-consta`, the patron asks for one of the two kinds; for a closing they also check that they are leaving the library. A request that cannot be met is refused at once with what stops it (item 1). One that can waits for the library. A patron has one request waiting at a time: asking again changes nothing and shows it (Koha: `opac-discharge.pl`). The patron may withdraw it. The desk may record one in the patron's name, with the same rules. Koha has no withdrawal, and a request that can never be met stays in its list.
21a. **Answering.** The requests that wait are listed at `/equipe/leitores/quitacoes`, the oldest first, 50 a page, with who asked, the kind, the day and what stops each one now; the Patrons hub counts them. Whoever issues statements opens it. Each leads to the page of the patron (item 11a), where it is answered: issuing the kind that was asked fills in the request; a closing answers a request of either kind, because it says all that "on the date" says; a statement "on the date" leaves a request to close waiting. Declining asks for a reason (1 to 500 characters), which the patron reads on their account.
21b. The page of the account shows the request that waits, the last one declined with its reason while no other came after it, and the statements issued, each with its code and its paper. One reversed says so, without the staff's reason. The link to it shows while the library issues statements, or the patron has one.
22. The library may choose that a request "on the date" is issued at once: `circulation.discharges.discharge_on_date_at_once`, off at first, under Administration, Policy choices, Discharge. Koha has nothing like it. The statement then has no issuing account, and its branch is the one of the desk that recorded the request or, when the patron asked, the patron's own. A request already waiting when the choice is turned on goes on waiting. "Closing" always waits for a person.
23. **The public page**, `/nada-consta`, takes a code, needs no sign-in, and answers with the kind, the day, the branch and the patron's initials. It is not a way to look patrons up: a code mistyped, invented, reversed, or of a patron anonymized or deleted has **one same answer**, "not confirmed". It works while the library does not issue statements, for those already issued. The code may come in the address (`?codigo=`), and the page is kept out of search engines and caches.
23a. **Attempts are limited**: after 10 codes not confirmed in 15 minutes from one address, any code, right or wrong, is refused with the time to wait (429). An empty field is not an attempt. The limit is not a choice of the library: with 80 random bits it only keeps a machine from trying without end.
23b. **The initials** are the first letter of each word of the name printed on the paper, without the words written in small letters ("Maria da Silva" gives "M. S.").

### A class at once

24. **A class** is a list of card numbers, typed, pasted or read with a scanner, at most 1,000 ([patron batches](patron-batches.md), item 5), and one of the two kinds. The page is `/equipe/leitores/quitacoes/turma`, under Patrons, for whoever issues statements (item 10). For a closing they also check that the patrons are leaving.
24a. **The preview** writes nothing. It says how many can have the statement, with the first 50 of them, and, for a closing, how many holds would be cancelled; it lists **every** patron who cannot, with what stops each one, and the numbers that are nobody's. The button repeats the number: "Issue 37 discharges". With none there is no button. The choice is read again at the button: if another number of patrons can have it, nothing is written and the new preview shows (409).
24b. **Writing** goes through the register of batches ([patron batches](patron-batches.md), items 1 to 4), in slices of at most 50 patrons, each a transaction. The conditions are checked again for each patron when the statement is written, and whoever cannot have it any more is left out with the reason; the others go on. Each statement is one like any other: it has its code, answers the request that waits (item 21a), shows in the patron's History, and may be reversed alone.
24c. **The class keeps its result**, at `/equipe/leitores/quitacoes/turma/{n}`: the kind, who, when, how many of how many, the statements, each with its paper, and who was left out, with the reason as it was then. The page of item 24 lists the classes before, the newest first, 50 a page, with how many there are. The statements and who was left out are by name, each list with its total. A class that stopped midway keeps the statements issued; asking again for the rest is a class of its own, and whoever was closed already is left out.
24d. **Reversing the class** reverses every statement of it that still stands, with one reason (items 17 to 19), for whoever has `reverse_discharges`, in slices as the writing. What was reversed alone before stays as it was. It ends once: a second reversal is refused.

### From Koha

25. Each row of `discharges` of a patron who comes is a statement of the kind "closing", with the moment of its request and of its issue. One without an issue is a request that waits; of several, the oldest waits, because a patron has one at a time (item 21), and none waits while the record is closed. Koha has no code, so the public page does not confirm it, and neither the paper nor the patron's page shows one: the page says that it came from Koha.
25a. **What holds.** In Koha the restriction of the type `DISCHARGE` is what keeps the record closed. When the patron still has it, the last statement issued is the closing in force and the restriction is its own: it leaves only by the reversal (item 14). A statement whose restriction was lifted in Koha, or that a later one replaced, comes as reversed, on the day of the switch, with no account and no reason, and the page says that it no longer held in Koha. Otherwise a patron who came back would be closed here. The enrolment stays as Koha has it, and the reversal does not move it. A restriction `DISCHARGE` with no statement comes as one the staff placed ([patrons from Koha](../migration/koha-patrons.md), item 14).

### Privacy

26. A statement is personal data: it is in the copy of the patron's data, moves with the record kept by a merge, with its entries in the History, and goes when the patron is anonymized or deleted ([LGPD](lgpd.md)). The reason of a reversal and the one of a declined request leave `audit_log` too. Request, withdrawal, answer, issue and reversal show in the patron's History.

## 2. Edge cases

1. A debt of one cent, or a debit paid down to its last cent: refused (item 3).
2. A loan and a debt: both are told (item 1).
3. A request made, then a loan: refused at the issue; the request goes on waiting (item 6).
3a. Two records merged, both with a request waiting: the one of the record kept goes on waiting, and the other goes with its record.
3b. Two desks answering the same request: the second is refused, because it no longer waits, or because the record is already closed.
4. A closing of a patron with no holds, or already restricted, or with the enrolment ended: issued.

## 3. Origin in Koha

- `Koha::Patron::Discharge` (`can_be_discharged`, `request`, `discharge`, `is_discharged`, `generate_as_pdf`), `members/discharge.pl`, `members/discharges.pl`, `opac/opac-discharge.pl`, the notice `DISCHARGE` of the module `members`, the table `discharges`, the preference `useDischarge`, `t/db_dependent/Patron/Borrower_Discharge.t`.

## 4. Parity

`required` for the conditions and for the holds and the restriction of the closing (items 1 to 6, 13 and 14).

`tools/koha-parity/discharges.pl` runs Koha's own module, with the checks its two pages make, over 27 cases of fictional patrons, in a transaction rolled back, and prints the state after each step. The recording is `crates/elzevir-domain/tests/data/koha-discharges-oracle.tsv`. It covers loans (one, several, on site, returned), debts (a cent, several, partly and wholly paid), credits with and without a debt, dependents, holds in the three states, restrictions, ended enrolments, and the order of request, issue and lifting.

Evidence so far: `crates/elzevir-domain/src/discharge_oracle.rs` compares what stops the statement in each of the 68 steps, and whether Koha accepted the request or the issue. `crates/elzevir-store/tests/discharges/oracle.rs` replays the 27 cases on the store and compares, after each step, the holds, the ended holds, the restrictions and the end of the enrolment, which differs as DEV-0030 says. `main.rs` and `closing.rs` beside it cover "on the date", the closing refused or failed halfway, and the reversal, and `crates/elzevir/tests/discharges_page/` goes from the refusal to the paper, and from the closing to its reversal, in the running server. `class.rs`, in both folders, covers the class: 37 of 40, a class that stopped midway, and the reversal of the whole. `crates/elzevir-store/tests/koha_migration.rs` covers what comes from Koha.

`free` for the kind "on the date", the paper, the code, the public page and the class at once.

## 5. Deviations

- **DEV-0030**: the closing ends the enrolment (item 15), approved with decision F-15.
- Koha calls a patron discharged while they have an issued statement and **any** restriction: with the discharge lifted and another restriction in force, it still says discharged (recorded case `restricted 10`). Here a closing is in force until it is reversed (items 14 and 17), whatever the other restrictions.

## 6. Out of this version

- One PDF with the papers of a whole class: the library's own template prints one statement (item 9), so each paper is opened from the page of the class. Koha issues one patron at a time.
- Statements about interlibrary loans in progress: Elzevir has none (`W6-03`).
- A term printed by the system (item 9).
