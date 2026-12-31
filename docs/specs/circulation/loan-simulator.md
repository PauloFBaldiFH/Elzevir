# The loan simulator

Card W4-18, eighth pull request. "Can this patron borrow this Item, until when, and why?" before
anything is lent. It is the administrative twin of the reasons the desk gives when it refuses
([checkout.md](checkout.md)): whoever writes a rule sees at once what the rule gives.

Koha has none. `smart-rules.pl` shows the matrix of rules, and whoever reads it works out by hand
which line applies, what the calendar does to the date, and what the patron's situation adds.

## The pages

1. `GET /equipe/admin/regras/simular`, linked from the rules page, for whoever changes some rule.
   It simulates any patron of a **category**.
2. Its form asks the category, the Item's barcode or a **circulation policy**, the branch of the
   desk (the session's at first), and the day of the loan (today at first). With a barcode the
   Item's own policy and branches count, and the policy chosen is not read.
   Without a category, or without both a barcode and a policy, it asks and simulates nothing.
3. `GET /equipe/leitores/{id}/simular`, linked beside the checkout field of the patron's record,
   for whoever works the desk. It simulates **that patron**, with their loans, debts, restrictions
   and enrolment. The gate of the patron's record stands in front of the address
   ([staff-profiles.md](../operations/staff-profiles.md), item 42b), and the page of the rules
   never takes a patron, so patron data stays behind the permission of the desk. It names the
   patron and tells their situation, so it is logged as an opening of the record
   (`patrons.view`), like the other pages of the record.

## The answer

4. **The same resolution and the same functions as the checkout.** For a patron and an Item it is
   the check of `circ.checkout` itself, read through the pool: what would refuse, what the desk
   would have to confirm, each with its value and source as the desk tells it. The account that asks
   is taken as the one that lends, so where the branches are kept apart
   ([branch-rules.md](branch-rules.md), item 11) it hears what the desk would tell it. For a category or
   a policy it is the rules alone: "no" when the limit of loans is zero, otherwise "yes, by the
   rules", and the page says that the rest depends on the patron and the Item.
5. **The due date** is the one the checkout gives: the loan period and the calendar of the branch
   whose rules decide the loan ([branch-rules.md](branch-rules.md), item 3; any patron of a
   category is taken as one of the desk's branch, and a policy as an Item on its shelf), the end of the enrolment where the library's choice says so, and the
   shorter loan of a title with many holds. When the desk has only to confirm, it is the date
   after the confirmation. When the checkout would refuse, it is the date the rules alone give.
6. When the days the branch is closed move the date, the page also says which date it would be
   without them.
7. **The rules that apply** are listed with their value, the scope they come from, and the rule
   that lost to them, as the rules page explains them: loan period and unit, hard due date, limits of loans,
   renewals, fine and its period, suspension, and holds. Where the loan is by the hour, the
   suspension says that it has no effect ([suspension.md](suspension.md), item 2a), and a hard due
   date before the day simulated says that the loan starts overdue ([checkout.md](checkout.md), item 34a).
8. Nothing of the loan is written: no loan, no charge, no notice, and no line in the History but
   the opening of the record (item 3).

## Failures

9. A barcode no Item has answers 404 with the form as typed; a day that is no date answers 422.
   A patron that does not exist answers 404. Without permission the refusal page names it.

## Out of scope

- Simulating a renewal: the record already rehearses it ([renewal.md](renewal.md), item 22).
- Simulating a value that was not saved: the preview of each choice and of each rule does that.

## Proof

10. A property test (`checkout`, `the_simulated_loan_is_the_loan_made`) generates periods, units,
    limits, closed weekdays, moments, and the choice about the end of the enrolment, simulates,
    lends, and compares: the due date is the same, and the simulator says "no" exactly when the
    checkout refuses.
