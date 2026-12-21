# Patrons and patron categories

> Status: task 3.1 complete, parts a (model and commands), b (search, record, and categories on screen), and c (registration and editing on screen). Based on Koha 26.05.05, [doc 03](../../architecture/03-reconstruction-strategy.md) (Phase 3 table, row 3.1), and [interface](../../UI_BIBFRAME_INTERACTION_SPEC.md) §18.4.

## 1. Behavior

### Patron categories

1. A category is a generic registry entry created by the library, like branches and circulation policies: a readable name (1 to 256 characters, unique) and an enrollment period. There are no built-in categories or abbreviations.
2. Enrollment period is **one** of two: a number of months (1 to 999) or a fixed expiry date.
3. Renaming a category or changing its period does not change expiry for already enrolled patrons. Deleting a category in use by a patron is rejected.

### Patron

4. Patron fields:

   | Field | Rule |
   |---|---|
   | Card number | required, unique, up to 32 characters, no surrounding spaces |
   | Surname | required, up to 256 characters |
   | Given name | optional, up to 256 characters |
   | CPF | optional, unique. Accepts punctuation and stores only the 11 digits. Both check digits are verified, and 11 identical digits are rejected |
   | Date of birth | optional, cannot be after enrollment |
   | Email | optional, up to 254 characters, with one `@` neither at the start nor end |
   | Phone | optional, up to 50 characters |
   | Address | optional, up to 512 characters |
   | Branch | required, from the branch registry |
   | Category | required, from the category registry |
   | Enrollment | date. On creation, today in the library time zone |
   | Expiry | date. On creation, calculated from the category when blank |
   | Staff note | optional, up to 1,000 characters, for staff only |
   | Reading history | retain or do not retain. The default is **do not retain** (interface §18.4) |

5. Expiry calculated from category: for a period in months, enrollment plus the months, limited to the month's last day when the day does not exist (31/01 + 1 month = 28/02 or 29/02). With a fixed date, use that date.
6. The patron is **expired** when the expiry date is earlier than today in the library time zone.
7. Creation returns the patron. Editing replaces all fields at once and requires the `row_version` read (concurrent edit is rejected). Each creation and edit goes to `audit_log` with the actor.
8. CPF is masked (`***.456.789-**`) on every screen. The full value appears in the edit field for users with patron registration permission, and on the record only via "Show ID number" (interface §18.4). The button submits the record form with its token to `POST /equipe/leitores/{id}/cpf`, which requires circulation permission, logs `patrons.reveal_cpf` in `audit_log` (in addition to opening, `patrons.view`) **before** showing the value, and returns the record with full CPF and `Cache-Control: no-store`. Wrong token or missing permission: 403. The English label is "ID number" and the pt-BR label is "CPF."
9. New permissions: **circulation** (Koha: `circulate`), to open the record and check out, and **patrons** (Koha: `borrowers`), to create and edit patrons and categories.

### On screen (part b)

10. **Search** at `/equipe/leitores?q=`, for users with circulation or patron permission. Text matches the full card number, CPF (with or without punctuation), and, with two letters or more, part of "surname given name" or "given name surname," case-insensitively. `%` and `_` are literal characters, not wildcards. Patrons come ordered by surname and given name, in pages of 50.
    - **Exact identifiers first (W1-20).** The search runs in two steps. The first asks only the unique indexes: the current card number, a former card number (item 30), and the CPF. When any of them finds a patron who is not anonymized, those patrons are the whole answer and the second step does not run, so a card scan costs the same with a thousand or a hundred thousand patrons. Only when the first step finds nobody does the second step look for part of a name and for the values of searchable additional fields ([patron-attributes.md](patron-attributes.md), item 14). A text that is one patron's card number and part of another patron's name therefore finds only the card's holder. Additional field values are not unique, so they stay in the second step even when compared whole. The first step reads each patron it found by row id from one table, so its plan does not depend on the planner's statistics, which can still describe a small library right after a bulk import.
    - The proof is the measurement `p3_measure_staff_pages` (`crates/elzevir/tests/patron_search_measure.rs`, ignored, run in release) and the bench `patron_search` (`crates/elzevir-store/benches/`): the search by card number stays below 5 ms with 1,000, 20,000, and 100,000 patrons. The search by a name only one patron has still reads every patron; a text index for names is task W2-08.
    - **True total and pages (W1-20).** The list says how many patrons the search found in all, never only how many the page shows: "Patrons 1 to 50 of 120. Refine the search or go to the next page." The page is in the address (`pagina`, from 1); "Previous page" and "Next page" keep the text typed, and a page past the end shows the last one. When the first page holds every patron found, no count runs; otherwise the second step counts its matches, which reads every patron like the search by a rare name (W2-08 makes both cheap). Printing cards and adding to a card batch take the patrons of the page shown.
    - **Arrow keys (W1-20).** On the list, `↓` from the search field moves to the first patron, `↓` and `↑` move between patrons, and `Enter` opens the one that has the focus. No patron is reached by `Tab` through the toolbar first. Each row shows card number, name, category, and expiry, with "expired" where applicable.
11. A search finding **one patron, by card number**, goes directly to the record (card scan).
12. **Record** at `/equipe/leitores/{id}`, on the other side of the access boundary (interface §18.1), requires circulation permission. Each opening goes to `audit_log` (`patrons.view`, who opened it and when) **before** data leaves the server. The record shows populated fields, masked CPF, and a notice if enrollment has expired.
13. **Categories** at `/equipe/leitores/categorias`, for users with patron permission: name and period (months **or** fixed date, rejecting both or neither), patron count per category, create, save, and delete. Rejections show on the same page.
13a. **Additional fields** at `/equipe/leitores/campos`, with patron permission and a link on the categories page: fields the library defines (text, date, or list), with the rules in [additional patron fields](patron-attributes.md).
14. The staff home page shows the "Patrons" link only to users with circulation or patron permission. Catalog pages carry no patron data.

### Registration and editing (part c)

15. **New patron** at `/equipe/leitores/novo` and **edit** at `/equipe/leitores/{id}/editar` require patron permission. Search shows "New patron" and the record shows "Edit patron" for users with that permission. Branch and category are dropdowns from registries. Without any categories, the form offers to create the first one in place (item 18b).
16. On new patron creation, enrollment is today in the library time zone and blank expiry comes from the category (item 5). On edit, enrollment stays as it was, and expiry is the value from the field.
17. The edit form is the only place that shows full CPF (item 8). Opening it also goes to `audit_log` as a record open (`patrons.view`). Invalid CPF, malformed date, and each rule in item 4 redisplay the form with the entered values and reason (422). Duplicate card number or CPF and concurrent edits return 409.
18. Saving an edit returns to the edit form with "Saved."; saving a new patron opens the record (item 18a). `elzevir staff add --circulation --patrons` grants both new permissions. The first administrator created by `init` already has both.

### Registration at the desk (`W1-22` of the evolution roadmap)

18a. **The record after saving.** Saving a new patron opens the patron's record at `/equipe/leitores/{id}?novo=1`, which says "Patron registered." with the focus in the checkout field ([checkout](checkout.md)), so the first loan follows without going back to the list. That needs the circulation permission, as every opening of the record does (item 12). An account with the patrons permission and without the circulation one goes to the edit form with "Saved.", as before: the record stays on the circulation side of the access boundary, and opening it to such an account is a change of item 12 that this item does not make.
18b. **No patron category yet.** On a new installation, the new patron form says that a category is needed and shows, inside the same form, the name and the enrolment months (1 to 999) of a first category, with "Create category". That button posts everything typed. Elzevir creates the category (the rules of items 1 to 3 and the patrons permission, as on the categories page) and shows the form again with every value kept and the new category chosen. A refused category (a name already used, months out of range) shows the reason, with the values kept. When a category was created in another tab, the next post finds it, and the form lists it with the values kept.
18c. **A possible duplicate.** Before the first save, the form compares what was typed with the patrons on file, not anonymized, by the self-registration rule ([patron account](../opac/patron-account.md), item 37): the same surname and given name without case and, when both dates of birth are known, the same date. A given name or date missing on either side is unknown, not a difference. When patrons match, nothing is saved: the form comes back (status 409) with the values kept, the list of matches (name, card number, date of birth), each linked to its record, and "Save anyway", which saves without asking again. At most 10 matches are listed, with how many there are in all. Koha: `Koha::Patrons::check_for_existing_matches` with `PatronDuplicateMatchingAddFields` at its default, as `members/memberentry.pl` uses it ("Not a duplicate").
18d. **Refusals keep what was typed.** A card number already used (409), a CPF already used (409), and every rule of item 4 (422) show the form again with every value kept, the new category and the duplicate answer included.

### Circulation on the patron record (task 3.6, part a; interface §18.3)

19. On the left, the record shows the patron's loans, earliest due first, connected to the record by orange lines: title, barcode, due date (with time only when it is not end of day), "overdue," and number of renewals. On the right are the record, current suspension ([suspension](suspension.md)), and the barcode checkout box, which names the desk branch and does not ask for it: it is the session's active branch, shown in the header (interface §22 item 2, item `W2-02`); without branches, the patron's branch.
20. `Enter` in the box checks out using the circulation commands ([checkout](checkout.md)). The date comes from the server in the library time zone. On success, the item enters the list and its connector is drawn (no animation with `prefers-reduced-motion`). Each rejection reason appears on the record. A confirmation prompt shows "Confirm and check out" and keeps the barcode in the box.
21. Each loan has **Renew** and **Check in** ([renewal](renewal.md), [check-in](check-in.md)). Check-in reports where the item goes and whether the patron was suspended.
22. **Check-in by scan** at `/equipe/circulacao/devolucao`, with circulation permission: barcode and desk branch, which stays the same between scans. The desk branch is the session's active branch, shown in the header and named next to the field; the desk does not ask for it (interface §22, item 2; item `W2-02`). A page opened before a change of branch in another tab keeps the branch it names until it is reloaded, so what the operator reads is where the Item is checked in. The response reports what happened to the item (checked in, was not on loan, found, where it goes, suspension applied), without patron name or card number.
23. Every circulation action requires circulation permission and the session token. Rejection returns 422. An action that happened returns 200, even when it requires attention (send to another branch).
24. **Checkout from a catalog badge.** With circulation permission, the green badge for an item with a barcode shows "⇄ Check out," which opens a box for the card number. Only the exact card number identifies the patron (never name or CPF). The desk is the branch where the item is. Rules match those on the patron side. A rejection appears inside the box, which stays open. `Esc` closes the box before anything else.
25. **Yellow badge.** A checked-out item appears as "Checked out" with the due date ("Due DD/MM") in the catalog, with no patron data in HTML.
26. **The arrow crosses the access boundary.** On the yellow badge, users with circulation permission see an arrow to `/equipe/circulacao/exemplar/{id}`. The server finds who has the item and redirects (303) to the patron record, which logs the open in `audit_log`. Without permission, 403 and no arrow.

### Renewing the enrolment and replacing the card (task 8.6a)

27. **Renewing.** With patrons permission, the record has "Renew enrolment", which posts with the record's token to `POST /equipe/leitores/{id}/matricula` and runs `patrons.renew_enrolment` with today in the library time zone. The new expiry is the category's period (item 5) counted from a base the library sets in `[circulation]` with `enrolment_renewal_base` (Koha: `BorrowerRenewalPeriodBase`): `now` (the default, as in Koha) counts from today, `expiry` from the current expiry, and `combination` from the later of the two. A category with a fixed date gives that date whatever the base. The record shows "Enrolment renewed until DD/MM/YYYY".
28. **Refusals.** An unknown or anonymized patron, or a date past the calendar, is refused on the record (422), writes nothing and leaves no line in `audit_log`. A category that requires a guarantor does not stop the renewal of a patron without one, as in Koha 26.05, whose `renew_account` does not check it ([guarantors](guarantors.md), item 5).
29. **Replacing the card.** With patrons permission, the record has "Replace card", with a field for the new number, which posts to `POST /equipe/leitores/{id}/carteirinha` and runs `patrons.replace_card`. An empty field takes the next number, as self-registration does ([patron account](../opac/patron-account.md), item 38), and a typed one follows item 4. A number another patron holds or held is refused, as is the patron's own, on the record (422). The record shows "New card number: …" with the button that prints the card ([patron cards](patron-cards.md)).
30. **The former number.** The number the card had is kept with the day it was replaced (`patron_former_cards`), so it is never given again, by hand or as the next number. The staff search by card number (item 10) also finds the patron by a former number, so a found card tells whose it was; checkout, the OPAC sign-in and SIP2 know only the current number, so a lost card stops working at once. Anonymizing the patron deletes their former numbers and removes them from `audit_log`, and the patron data export lists them ([LGPD](lgpd.md)).
31. **Audit.** Each renewal records the patron, the base and today; each replacement the patron and the number typed, if any.

### Merging a duplicate record (task 8.6b)

32. **Merging.** With patrons permission, the record (the one kept) has "Merge into this record", with a field for the card number, current or former (item 30), of the duplicate and a box saying both records are the same person and the other is deleted for good. It posts with the record's token to `POST /equipe/leitores/{id}/mesclar` and runs `patrons.merge` with today in the library time zone. Without the box ticked nothing is written and the record says why (422). Koha merges from the patron search, several at once; here one record at a time, from the record kept.
33. **What moves.** As Koha's `merge_with` does, into the record kept: loans, the reading history (`returned_loans`), holds and ended holds, the account (debts, payments and their links, so the balance adds up), notices, the values of additional fields, the purchase suggestions ([suggestions](../acquisitions/suggestions.md), task 11.1a), the patron's lists, shares and the titles they added to lists ([OPAC lists](../opac/lists.md), item 29), places on routing lists, where the record kept keeps the better of two places ([routing lists](../serials/routing-lists.md), item 19), and the origins of the Koha migration. A field that does not repeat keeps the value of the record kept when it has one, as in Koha; the other values move, a repeated value included. Restrictions move; a kind both records hold is kept once here (one per kind), with the later end, and one without an end wins, which is how long Koha restricts the patron after keeping both. An overdue notice the record kept already has for the same level, branch, transport and day takes the items of the other one. The last checkout day becomes the later of the two.
34. **What goes.** The other record is deleted with its guarantor links on both sides (Koha's `borrower_relationships` cascade), its due-notice preferences, its password and a pending password link, and its Telegram chats. Its card number and former numbers become former numbers of the record kept (item 30), so they are never given again and still find the person at the desk; Koha frees the number. The record shows the number merged and how many loans, holds and account entries moved.
35. **Refusals.** An unknown or anonymized record kept, an empty or too long number, a number no patron on file has or had (anonymized patrons are not on file), or the record's own number is refused on the record (422), writes nothing and leaves no line in `audit_log`.
36. **Audit.** Each merge records the record kept, the number typed and today. Anonymizing the record kept later also removes the merged record's data from `audit_log`, since its number is a former number of the record kept ([LGPD](lgpd.md), item 5).

### The situation (`W2-03` of the evolution roadmap)

37. **One list of what stops or conditions serving the patron.** The patron's situation is read through the pool at the desk's branch and the server's now. It has no logic of its own: each line is what an operation's own check answers for the patron, asked without an Item, so the list and the decision of the operation never disagree for the same situation (Pass 3, document 32, S-CRD-02).
38. **Checkout lines.** The checkout check ([checkout](checkout.md)) runs with an Item that stops nothing (on the shelf, for loan, held for no one) and the patron's own facts: suspension, expired registration, their debt and the debt of their guarantees and family against each limit, and the loan limit of item 39. Each reason it gives is a line, in Koha's order: those that make the checkout impossible, those that ask to confirm or for a desk exception ([desk exceptions](desk-exceptions.md)), and the warnings of a debt that does neither.
39. **The loan limit.** The limit listed is the one every checkout at the desk's branch passes whatever the Item's policy: `patron_maxissueqty` (and its on-site limit) for the patron's category at that branch, counting the patron's loans whose Items are held there, as the checkout counts them. A limit of one policy (`maxissueqty`), and a missing rule for a policy, depend on the Item and show only on that checkout's refusal.
40. **Renewal lines.** The renewal's overdue and fine blocks ([renewal](renewal.md), item 2) are asked with any overdue loan of the patron as "another loan overdue": `OverduesBlockRenewing` at `block` with an overdue loan, or a balance above `FineNoRenewals`, stops every renewal and is listed. At `blockitem` only the overdue loan itself is refused, which its loan card already says, so it is not listed. The renewal count, the earliest date and a hold on the Item belong to one loan and are not listed.
41. **Hold lines.** The check of the patron that every hold runs first ([holds](holds.md)) is asked with the patron's holds, with the settings of a hold the staff place: a suspension, a debt above the limit of holds placed by staff (none by Koha's default) and the most holds a patron may have.
42. **In good standing.** An empty list says the patron is in good standing. An unknown or anonymized patron has no situation.
43. **Proof.** A property test draws patrons, Items, loan limits, settings and loans and checks that the checkout lines are the patron's reasons of the checkout decision with the same values, that a listed limit is passed by every checkout at the branch, that a renewal line refuses every loan of the patron, that a refusal of a loan not itself overdue is listed, and that the hold line is the hold check's answer. Store tests compare the list with the next real checkout and renewal.
44. **Reading only.** The situation writes nothing and opens nothing: the record that shows it logs its own opening (item 12).

## 2. Origin in Koha

- `categories` and `borrowers` tables (`reference/koha/installer/data/mysql/kohastructure.sql`).
- `Koha::Patron::Category::get_expiry_date` (months with `end_of_month => 'limit'`, or `enrolmentperioddate`) and `Koha::Patron::is_expired`.
- Renewal: `Koha::Patron::renew_account` and `members/setstatus.pl` (`reregistration=y`, with `borrowers` `edit_borrowers`). Koha compares now, with its time, to the expiry at midnight for `combination`, so on the expiry day itself it counts from today, the same day.
- Oracle (Koha 26.05.05, 2026-12-05, fictional patrons and categories in a transaction rolled back afterwards): with each of `now`, `dateexpiry` and `combination`, `renew_account` gave the dates of item 27 for an expiry ahead of today, behind it and on it, for a 12-month and a 1-month category (31 January plus one month is 28 February) and for a fixed date (always that date). A child of a category that `can_be_guarantee`, with `ChildNeedsGuarantor` on and no guarantor, was renewed: `members/setstatus.pl` catches a `NoGuarantor` that `renew_account` never throws.
- Merging: `Koha::Patron::merge_with` (`$RESULTSET_PATRON_ID_MAPPING`, `Koha::Patron::Debarments::UpdateBorrowerDebarmentFlags`) and `members/merge-patrons.pl` (`borrowers` `merge_borrowers`), with `t/db_dependent/Koha/Patrons.t` (`Test Koha::Patrons::merge`). Oracle (Koha 26.05.05, 2026-12-05, fictional patrons in a transaction rolled back afterwards): merging a record into one that guaranteed it and that guaranteed a third patron left no guarantor link on either side; the kept record had all three restrictions and `debarred` 9999-12-31 (one without an end); the debt moved with the balance; a field that does not repeat kept the kept record's value and a repeating field held both records' values, the same value twice included; the record's own number and an unknown one were skipped; the merged record went to `deletedborrowers` and its card number could be given to a new patron at once.
- Replacing the card: Koha changes `borrowers.cardnumber` on the patron form and marks a lost card with `borrowers.lost`, which blocks checkout (`CARD_LOST`), OPAC renewal and SIP2 until the staff untick it. Here the replacement does both at once: the old number stops working when the new one is given.
- `circulate` and `borrowers` permissions (`installer/data/mysql/mandatory/userflags.sql`).

## 3. Parity

`livre` (registration and interface), except expiry, which follows Koha (items 5 and 27). Evidence: unit tests in domain (CPF, mask, expiry) and `elzevir-app::patrons` (field limits), and `crates/elzevir-store/tests/patrons.rs` (create, edit, duplicate card number and CPF rejections, category in use, concurrent edit, `audit_log`, search, and recording open). `crates/elzevir/tests/patrons.rs` with the actual server: permissions for each page, search by name, card number opening the record, masked CPF, "Show ID number" with `patrons.reveal_cpf` in `audit_log`, open in `audit_log`, categories with months or a date, registration with invalid CPF and duplicate card number rejected, full CPF only on the edit form, concurrent edit rejected. Renewal and replacement (items 27 to 31): `elzevir-domain` (each base, the end of the month, a fixed date), `crates/elzevir-store/tests/patron_enrolment.rs` (bases, a renewal without the guarantor a category requires, numbers never given again, search by a former number, export, anonymization) and `crates/elzevir/tests/patron_enrolment_page.rs` (the record's buttons, permissions and token). Merging (items 32 to 36): `crates/elzevir-store/tests/patron_merge.rs` (each table moved or dropped, fields that do not repeat, restrictions of one kind, a shared overdue notice, refusals, the former number, anonymizing afterwards) and `crates/elzevir/tests/patron_merge_page.rs` (the record's form, the box, permissions and token).

## 4. Edge cases

1. Enrollment on 31/01 in a 1-month category: expiry on the last day of February.
2. CPF `111.111.111-11`: check digits match, but it is rejected.
3. Card number with surrounding spaces: stored without spaces. A duplicate after trimming is rejected.

## 5. Deviations

- Koha has category type (adult, child, professional, organization, statistical), minimum and maximum age, enrollment fee, and dozens of options per category. These come when a task requires them (debt limit in 3.4, notices in 3.9).
- Koha charges the category's enrolment fee again on renewal (`add_enrolment_fee_if_needed`). Categories here have no enrolment fee, so a renewal charges nothing. Koha's `date_renewed` is not kept: `audit_log` has each renewal.
- Koha keeps a merged record in `deletedborrowers` and frees its card number; here the record is deleted, `audit_log` keeps the merge, and the number stays taken by the person (item 34). Koha's merge page can also copy chosen fields of the merged record into the kept one; here the staff edit the kept record. Koha refuses to merge into or from a `protected` patron; there are no protected patrons here.
- Koha lets a patron renew their own enrolment on the OPAC where the category allows it (`is_eligible_for_self_renewal`). That is outside this version.
- Koha keeps reading history by default (`privacy = 1`). Elzevir keeps it only with consent.

## 6. LGPD

Entire patron commands go into `audit_log`, as with any command (the log can be replayed). Anonymizing a patron also removes their data from those entries ([LGPD](lgpd.md), item 5).
