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

10. **Search** at `/equipe/leitores?q=`, for users with circulation or patron permission. Text matches the full card number, CPF (with or without punctuation), and, with two letters or more, part of "surname given name" or "given name surname," case-insensitively. `%` and `_` are literal characters, not wildcards. Up to 50 patrons, ordered by surname and given name. Each row shows card number, name, category, and expiry, with "expired" where applicable.
11. A search finding **one patron, by card number**, goes directly to the record (card scan).
12. **Record** at `/equipe/leitores/{id}`, on the other side of the access boundary (interface §18.1), requires circulation permission. Each opening goes to `audit_log` (`patrons.view`, who opened it and when) **before** data leaves the server. The record shows populated fields, masked CPF, and a notice if enrollment has expired.
13. **Categories** at `/equipe/leitores/categorias`, for users with patron permission: name and period (months **or** fixed date, rejecting both or neither), patron count per category, create, save, and delete. Rejections show on the same page.
13a. **Additional fields** at `/equipe/leitores/campos`, with patron permission and a link on the categories page: fields the library defines (text, date, or list), with the rules in [additional patron fields](patron-attributes.md).
14. The staff home page shows the "Patrons" link only to users with circulation or patron permission. Catalog pages carry no patron data.

### Registration and editing (part c)

15. **New patron** at `/equipe/leitores/novo` and **edit** at `/equipe/leitores/{id}/editar` require patron permission. Search shows "New patron" and the record shows "Edit patron" for users with that permission. Branch and category are dropdowns from registries. Without any categories, the form tells users to create one first.
16. On new patron creation, enrollment is today in the library time zone and blank expiry comes from the category (item 5). On edit, enrollment stays as it was, and expiry is the value from the field.
17. The edit form is the only place that shows full CPF (item 8). Opening it also goes to `audit_log` as a record open (`patrons.view`). Invalid CPF, malformed date, and each rule in item 4 redisplay the form with the entered values and reason (422). Duplicate card number or CPF and concurrent edits return 409.
18. Saving returns to the edit form with "Saved." `elzevir staff add --circulation --patrons` grants both new permissions. The first administrator created by `init` already has both.

### Circulation on the patron record (task 3.6, part a; interface §18.3)

19. On the left, the record shows the patron's loans, earliest due first, connected to the record by orange lines: title, barcode, due date (with time only when it is not end of day), "overdue," and number of renewals. On the right are the record, current suspension ([suspension](suspension.md)), and the barcode checkout box with the desk branch (list of branches, starting with the patron's branch).
20. `Enter` in the box checks out using the circulation commands ([checkout](checkout.md)). The date comes from the server in the library time zone. On success, the item enters the list and its connector is drawn (no animation with `prefers-reduced-motion`). Each rejection reason appears on the record. A confirmation prompt shows "Confirm and check out" and keeps the barcode in the box.
21. Each loan has **Renew** and **Check in** ([renewal](renewal.md), [check-in](check-in.md)). Check-in reports where the item goes and whether the patron was suspended.
22. **Check-in by scan** at `/equipe/circulacao/devolucao`, with circulation permission: barcode and desk branch, which stays the same between scans. The response reports what happened to the item (checked in, was not on loan, found, where it goes, suspension applied), without patron name or card number.
23. Every circulation action requires circulation permission and the session token. Rejection returns 422. An action that happened returns 200, even when it requires attention (send to another branch).
24. **Checkout from a catalog badge.** With circulation permission, the green badge for an item with a barcode shows "⇄ Check out," which opens a box for the card number. Only the exact card number identifies the patron (never name or CPF). The desk is the branch where the item is. Rules match those on the patron side. A rejection appears inside the box, which stays open. `Esc` closes the box before anything else.
25. **Yellow badge.** A checked-out item appears as "Checked out" with the due date ("Due DD/MM") in the catalog, with no patron data in HTML.
26. **The arrow crosses the access boundary.** On the yellow badge, users with circulation permission see an arrow to `/equipe/circulacao/exemplar/{id}`. The server finds who has the item and redirects (303) to the patron record, which logs the open in `audit_log`. Without permission, 403 and no arrow.

## 2. Origin in Koha

- `categories` and `borrowers` tables (`reference/koha/installer/data/mysql/kohastructure.sql`).
- `Koha::Patron::Category::get_expiry_date` (months with `end_of_month => 'limit'`, or `enrolmentperioddate`) and `Koha::Patron::is_expired`.
- `circulate` and `borrowers` permissions (`installer/data/mysql/mandatory/userflags.sql`).

## 3. Parity

`livre` (registration and interface), except expiry, which follows Koha (item 5). Evidence: unit tests in domain (CPF, mask, expiry) and `elzevir-app::patrons` (field limits), and `crates/elzevir-store/tests/patrons.rs` (create, edit, duplicate card number and CPF rejections, category in use, concurrent edit, `audit_log`, search, and recording open). `crates/elzevir/tests/patrons.rs` with the actual server: permissions for each page, search by name, card number opening the record, masked CPF, "Show ID number" with `patrons.reveal_cpf` in `audit_log`, open in `audit_log`, categories with months or a date, registration with invalid CPF and duplicate card number rejected, full CPF only on the edit form, concurrent edit rejected.

## 4. Edge cases

1. Enrollment on 31/01 in a 1-month category: expiry on the last day of February.
2. CPF `111.111.111-11`: check digits match, but it is rejected.
3. Card number with surrounding spaces: stored without spaces. A duplicate after trimming is rejected.

## 5. Deviations

- Koha has category type (adult, child, professional, organization, statistical), minimum and maximum age, enrollment fee, and dozens of options per category. These come when a task requires them (debt limit in 3.4, notices in 3.9).
- Koha keeps reading history by default (`privacy = 1`). Elzevir keeps it only with consent.

## 6. LGPD

Entire patron commands go into `audit_log`, as with any command (the log can be replayed). Anonymizing a patron also removes their data from those entries ([LGPD](lgpd.md), item 5).
