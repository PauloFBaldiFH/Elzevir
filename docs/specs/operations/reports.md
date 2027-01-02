# Fixed reports

> Status: task 5.7. Basis: Koha 26.05.05, [doc 03](../../architecture/03-reconstruction-strategy.md) (Phase 5 table, row 5.7): predefined reports without free-form SQL.

## 1. Behavior

### Circulation

1. A period includes its first and last days. A period that ends before it starts is rejected. A stored timestamp includes the library time zone, so its date is the date in that zone.
2. **Checkout category.** An open checkout counts under the patron's current category. A closed checkout counts under the category the patron had at check-in, stored on the checkout (`returned_loans.category_id`, migration 68). It stays there even if the patron opts out of history, is anonymized, or leaves, as in Koha's `statistics` table. The migration fills in closed checkouts that still had a patron. Koha migration stores the migrated patron's category. Deleting a category moves its closed checkouts to "no category."
3. **Circulation by branch and category.** For each branch and category, count checkouts during the period at the lending desk's branch and returns during the period at the receiving branch. Rows are ordered by branch name and category ("no category" last), followed by a total row.
4. A checkout and return in the same period each count separately.
4a. **In-house uses** ([check-in](../circulation/check-in.md), items 10 to 13) count at the branch of the desk where they were recorded, in their own column. They have no patron, so they count under "no category" (Koha's `statistics` `localuse` rows from a check-in have no `categorycode`).

### Collection

5. **Collection by class and content.** Count active items by DDC main class and content type. The main class is the hundreds range (000 to 900) of the first spine label line (split as in [labels](../catalog/labels.md), item 4) that starts with three digits or more. `869.3 A474d` is 800–899, and `J 028.5 L732m` is 000–099. A call number without a class goes to "no class."
6. Content comes from the Instance icon (Work and Instance, [complete BIBFRAME](../catalog/complete-bibframe.md), item 15). Use "not described" when there is no content description.
7. Rows are ordered by class (no class last) and then by content type, followed by the total.

### Patrons

8. **Active patrons.** For each home branch and category, count non-anonymized patrons and, within that group, active patrons who checked out an item on or after the given date.
9. Each patron stores the date of their last checkout (`patrons.last_issued_on`, migration 68, as a checkout marks Koha's `borrowers.lastseen`). Each checkout updates it, including desk, self-checkout, and Koha migration. Migration fills the date from checkouts that still had a patron. "Active since a date" means the last checkout occurred on or after that date, so the count is exact without retaining history. A checkout that was undone ([checkout](../circulation/checkout.md), items 38 to 43) counts nowhere, and gives the date back. The last day a patron was active by any of the uses the library counts is another date, kept only where the library asks for it ([LGPD](../circulation/lgpd.md), item 61).

### Payments

9a. **Payments received by method** (evolution roadmap item `W2-13`). For a period, the payments received ([account](../circulation/account.md), items 35 and 51), by the branch they were received at and by payment method: how many and how much. A payment without a method counts under "Not stated". A voided payment counts for nothing. What was paid in a sale ([sales](../circulation/sales.md)) counts too, with or without a patron. Write-offs, replacements and compensations receive no money and are not here.
9b. The refunds handed to the patron (account, item 46) are money that left. They have a row of their own in each branch and a column of their own, so what was received and what was handed back are never mixed in one figure. One voided because no money had left (account, item 48a) counts for nothing.
9c. Rows go by branch name (no branch last), then by method ("Not stated", then the refunds, last), then the total. The totals equal the sums of the account entries they come from. It has no patron data.
9d. It is read by staff who receive payments. Another account does not see the form, and gets the reason with a 403 when it asks for the address. Koha: `reports/cash_register_stats.pl`.

### Uses of the cash registers

9h. **Received by use of the cash register** ([cash register](../circulation/cash-register.md), item 43). For a period, one line for each use of a register that stopped taking money, by branch, register and time. Its day is that of the first count, so a reason given the next morning moves no money to another day. A cash-up of Koha has the day Koha made it.
9i. Each line has what was received in the drawer, what was received by other methods, what was handed back, what was expected, the last count, and what was missing or too much, each in a column of its own so that no figure needs a sign. A total row follows. A cash-up of Koha has no expected amount, count or difference, because nobody counted.
9j. Unlike the other fixed reports, it has only the branches the account works at, as the pages of the registers do. It is read by who operates the register (`cash_sessions`); another account does not see the form, and gets the reason with a 403. While the module is off there is no such report (422). It names no patron.

### Entries without a purchase

9e. **What came without a purchase.** For each gift or exchange ([gifts](../acquisitions/gifts.md)) received in the period, one line with its number, the day it came and the branch that received it, the first received first.
9f. Each line counts the copies that came and, of those, the accepted, the refused and the ones that wait for a decision, followed by a total row. An entry without titles counts zero. The counts are the decisions as they are now: a title decided after the period still counts in the line of the entry it came in.
9g. The report names no donor, so it has the same access as the other fixed reports. Who gave each entry is on its own page, for staff with the permission **gifts**.

### Screen

10. **Reports** at `/equipe/relatorios` are available to any signed-in staff member, except the payments (item 9d) and the uses of the cash registers (item 9j), and contain only counts, without patron data. The link is in the Reports module in the navigation bar.
11. The page has a form for each report. Circulation asks for a period (the first day of the month through today by default). Collection asks for nothing. Patrons asks for the start date (one year before today by default). Payments, uses of the cash registers and entries without a purchase ask for a period, as circulation does. The requested report appears in a table below the forms.
12. Each table has a "Download CSV" link for the same report: `relatorio-circulacao.csv`, `relatorio-acervo.csv`, `relatorio-leitores.csv`, `relatorio-recebido.csv`, `relatorio-caixas.csv`, or `relatorio-entradas.csv`. It includes headers and text in the page language, the total row, and is written as every CSV file of a list is ([inventory](../catalog/inventory.md), item 12).
13. An invalid date, reversed period, or unknown report returns to the page with a message (422).

### Institutional scope

The fixed reports aggregate data from all branches in the institution.
The branch selected at the desk identifies where the circulation operation
occurred. Staff interface permissions apply across the institution. The page and CSV check current `staff_interface`
permission on each request. The studio also requires `report_studio`.
Access to fixed totals grants no access to individual circulation records.

### Individual open loans

From **Reports**, circulation staff can select **Open loans at assigned branches**.
The page says how many there are and lists 50 at a time, the first due first, with the
issuing desk, the barcode, the title and the due date. It names no patron.
Choose **Show overdue loans** to include only currently open loans with a due date
earlier than the selected day. The date defaults to today in the library’s time zone.
**Days overdue** counts calendar days from the loan’s local due date to the selected
day, including weekends and holidays. Pagination preserves the selected date.
The desk's own list of the loans overdue at the active branch, which asks for no report
branch, is [another screen](../circulation/overdue-list.md).

The server checks the operator's staff and circulation permissions and joins the
current branch assignments before paginating. Accounts start with zero assignments,
including on upgrade. A checkout disappears from the report when returned.

### Report branches

The branches an account may read are its **report branches**. Whoever manages
staff accounts grants and revokes them on the staff account's page
(`/equipe/admin/perfis/contas/{id}`, reached from **Staff profiles**), and
each grant and revocation shows in the History of the account and of the
branch ([staff profiles](staff-profiles.md), items 31 to 39). Nobody grants
report branches to their own account. The administrator created by
`elzevir init` gets the first branch, and the Koha switch grants the home
library to accounts that ran Koha reports.

Each report page that reads individual records says which branches the
account reads and why: "You see individual loans and returns at: Central,
North. These are your report branches; whoever manages staff accounts grants
them." An account with none reads, instead, that it has no report branches
and that whoever manages staff accounts grants them on its account page.

The command line keeps doing the same with the service stopped, using the
same data directory as the server, for an institution whose only
administrator needs a branch:

```sh
elzevir staff report-branch --data-dir ./data --login ana --branch 2
elzevir staff report-branch --data-dir ./data --login ana --branch 2 --revoke
```

Assignments apply to individual loan reports and the Studio circulation template.
The fixed aggregate reports retain their institution-wide scope.

### Daily returns

Under **Reports**, circulation staff can choose **Daily returns at assigned branches**.
The selected day defaults to today in the institution’s time zone. The report uses
the local date recorded at check-in and lists the receiving branch, the barcode, the title and
the time for each return. For a cross-branch return, access follows the receiving
desk. Each page checks current permissions and branch assignments, and displays
up to 50 returns, the first returned first, with how many the whole day has and
links to the page before and the page after. Returns remain countable after
anonymization. The report never reads the patron ID.

### Circulation in Report Studio

Open **Report templates** and choose **Checkouts and returns**. Choose one
assigned branch and an inclusive period of up to 366 days. The form defaults to
the start of the current month through today in the institution's time zone.
**Group by** defaults to **Local date**, with one row per active day. Choose
**Patron category** for one row per active category over the whole period.
Both views show a period total, including zero for a period without activity.
An invalid or reversed range is refused.

Category totals follow the fixed circulation report. Open loans use the
patron's current category. Completed loans use the category recorded at
check-in for both events, even when the patron changes category or their
history is anonymized. A deleted or missing category counts under **No category**
at the end of the table. Names reflect the current category registry.
The template counts transactions. One patron can contribute several transactions. Small groups can have
a count of one. The category view omits individual dates and times.

An open or returned loan contributes one checkout at the issuing desk on its
recorded issue date. A returned loan also contributes one return at the
receiving desk on its recorded return date, even after anonymization. Use the
date in the recorded offset. Renewals and in-house uses add no events.

The template requires staff interface, Studio and circulation permissions.
The assigned branch is checked in the read snapshot and again before delivery.
There is no implicit access to all branches. **Download as CSV** runs the same
bounded report with current permissions and additionally requires report export.
The table, charts and CSV share the selected grouping and counts. The template
exposes no individual event records, patron or item identifiers, saved definitions
or new source for staff SQL.

### Comparing circulation across assigned branches

Open **Report templates** and choose **Circulation by branch**. Select an
inclusive period of up to 366 days. The initial range is the start of the
current month through today in the institution's time zone. The report covers
all currently assigned branches in name order, including branches with no
activity. The table, charts and `relatorio-circulacao-unidades.csv` show
checkouts, returns and in-house uses separately. The final row sums each
column across the assigned branches.

Use the same local dates and event rules as the institutional circulation
report. A checkout in A followed by a return in B contributes to each desk
only when that desk is assigned and its event falls in the period. Count each
recorded in-house use at its own desk, even for repeated uses of the same Item.
These events have no patron. They remain outside the single-branch daily and
category views.

The server determines the branch list. Require the same circulation, Studio
and export permissions as the single-branch report. Recheck the full assignment
list before delivery and discard the result on a mismatch. No assignments
means no report. Expose no identifiers, individual dates, categories or history.

### Editable circulation comparison

In Report templates choose **Edit circulation by branch** to start a private
block report. The source `branch_circulation_v1` (block version 101) has one
row per assigned branch, ordered by name and then internal ID, including desks
with zero activity. The selectable fields are `branch_name`, `checkouts`,
`returns` and `local_uses`. Only the three counts accept integer comparisons.
Use the existing column controls, Boolean filters, undo and redo. The filter
applies to totals after grouping, including measures omitted from the output.

Select up to 366 inclusive local days. Dates default to the start of the current
month through today. Saving a revision or transferring a definition preserves
the columns and filter only. The dates, integer value, assignments and results
are runtime inputs. Reopening requires current circulation access and at least
one assigned branch. Each preview and download recomputes the comparison and
rechecks all assignments before delivery. The usual preview limits and download
formats apply. Use the fixed comparison for a complete table with totals.

The operator cannot supply SQL, reference inventory fields or use inventory
paging, counts or full exports with this source. Only validated blocks execute
on a disposable database populated with branch labels and counts. Event rows,
patrons, items and branch identifiers never enter the editor projection.

### Guided circulation report (IA6a)

In Report templates choose **Describe a circulation report**. An operator with
current staff, Studio and circulation access and at least one assigned branch
can ask for a new editable comparison. This local assistant has no Koha counterpart.

- `Compare checkouts and returns by branch from 2026-03-01 to 2026-03-31`
- `Compare empréstimos e devoluções por unidade de 2026-03-01 a 2026-03-31`

The introductory `compare` is optional. Choose one to three different measures
in display order, separated by commas or the language's conjunction. The third
measure is `in-house uses` or `usos locais`. Require the branch grouping and
either two inclusive ISO dates or a supported relative period. Ignore case and accents. Accept up to 256 characters
without controls. Reject the entire request on unknown fields, unsupported conditions,
individual records, invalid dates or periods outside the Studio limit.

GET and POST `/equipe/relatorios/estudio/assistente` require the same access.
Submit only the request and CSRF token by form POST (4 KiB maximum). Return
an uncached unsaved version 101 block editor, or 422 with guidance without
echoing an unsupported request. The branch name comes first. Only the selected
counts follow. Dates are editable runtime parameters. No SQL input, provider
calls, transcript, preview, save or export on submission. Each later action
uses the ordinary Studio controls, current grants and limits described above.

### One count condition in a guided request (IA6c)

After the period, optionally add one condition on a selected measure.
For example, append `with at least 10 checkouts` or
`com pelo menos 10 empréstimos` to the corresponding example above.
The condition applies to each assigned branch's total for that period.

| English after `with` | Brazilian Portuguese after `com` | Studio predicate |
| --- | --- | --- |
| at least | pelo menos | greater_or_equal |
| more than | mais de | greater |
| at most | no máximo | less_or_equal |
| fewer than | menos de | less |
| exactly | exatamente | equal |

Require the same language throughout. Follow the comparison with an unsigned
decimal integer from 0 through 4294967295 (exact in browser number controls)
and the measure. Allow singular names for 1. Reject signs, leading zeroes,
fractions, ranges, repeated conditions and trailing instructions. Never
drop a rejected condition or silently add a column.

Show the editable predicate in the blocks and the number in the separate
runtime parameter. With no condition, keep the original unfiltered blocks
and default parameter. Saving preserves only the predicate and columns.
For a single numeric comparison the preview explanation also identifies
the executed operator and integer. Label them with the field when rows
are present. For an empty sample label them as a filter so the threshold
cannot be mistaken for a reported count. Retain the general filter notice
for compound expressions.

### Relative circulation periods (IA6d)

After `by branch` or `por unidade`, replace the entire date range with one
of the following phrases in the request language.

| English phrase | Inclusive local days |
| --- | --- |
| today | The submission date |
| yesterday | The previous calendar day |
| this month | First of this month through today |
| last month | The previous calendar month in full |
| in the last N days | Today and the preceding N minus one days |

The request form lists the corresponding phrases in the operator's language
(`studio-guided-period` in the English and Brazilian Portuguese language packs).
For example, `Compare returns by branch last month with at least 10 returns`
and `Compare devoluções por unidade no mês passado com pelo menos 10 devoluções`
prepare the same comparison. The rolling window accepts 2 through 366
in ASCII decimal without signs, separators or leading zeroes. Use `today`
or `hoje` for one day. Refuse ambiguous periods, mixed languages, trailing
instructions and out-of-range dates as a whole.

Use the library's civil date at submission. Count calendar days across
year boundaries, leap days and clock changes. The editor shows the two
resolved dates before execution. Preview, explanation and downloads use
the dates submitted from the editor, including any manual edits. A saved
definition keeps neither these dates nor a rolling period. No implicit
execution or extra data access.

### Reading a circulation preview (IA6b)

After a successful HTML preview of editable circulation blocks, open
**Explain this preview** by keyboard or pointer. Both guided and manual
definitions use the same explanation. Opening it makes no request. It
describes the last executed period and projection even after unsent edits.

- Show the inclusive dates, the number of assigned branches sampled, how
  many rows are shown and whether a block filter was applied. Distinguish
  source truncation from omitted matching rows. Never extrapolate.
- For each selected count in column order, give its exact subtotal across
  the displayed rows and the number of those branches with activity. Explain
  the counting unit. Repeated events count separately. Different branches
  with identical labels remain different rows. Branch names are optional
  in the projection and never copied into the explanation.
- With no matching rows, say so without inferring zero activity. With rows
  but no measures, do not offer a numeric explanation. Invalid cells or a
  mismatch with the executed columns suppress the explanation entirely.
- Derive notes only from the authorized version 101 preview already returned
  by Studio. No reads, provider, persisted summary, patron information or new
  permissions. Keep other sources, export files and save operations unchanged.

### Registered and active patrons in Report Studio

Open **Report templates** and choose **Registered and active patrons**. Select
one assigned home branch and a **Borrowed since** date, initially one year
before today in the institution's time zone. The date is inclusive. There is
no end date because this report measures the current population. An invalid
date is refused, including on CSV requests.

Count each non-anonymized patron once in their current home branch and category.
Include expired registrations. A patron with no checkouts counts only in the
registered total. A patron whose latest checkout was on or after the selected
date counts in both columns, regardless of the lending desk or later returns.
Changing the date affects only the active count. The table lists categories
with registrations and a total, including a zero total for an empty branch.

The same Studio, circulation, branch and CSV checks as for checkouts and
returns apply. The date defaults and counts follow the institutional patrons
report. Charts and CSV use the same grouped results as the table. Counts can
be as small as one. The report returns no identifiers, contact details,
individual checkout dates or loan history.

### Comparing registered and active patrons across assigned branches

In **Registered and active patrons**, choose **Compare assigned branches**
in the branch selector. The default remains a single branch by category.
The comparison shows one row per assigned home branch in name order, including
zero counts for branches without eligible registrations. The total covers
only these branches. Each patron belongs to a single home branch, so moving a
registration between two included branches leaves the overall count unchanged.
The date, anonymization and access rules above still apply.

The server determines the assignments for each run and each CSV export.
If the set of assignments changes during a comparison, discard the result.
No assignments means no report. The table, charts and
`relatorio-leitores-unidades.csv` contain branch names and the two counts.
The single-branch event form continues to require an individual branch.

### Editable patron comparison

Choose **Edit patron counts by branch** to work with one row per assigned
home branch in the block editor. The source `branch_patrons_v1` (version 102)
publishes `branch_name`, `registered` and `active`. Use the same population
and inclusive **Borrowed since** date as the fixed comparison. Reject any end
date. Only the counts accept integer comparisons. Filters apply after grouping
and may use an unselected count.

As with editable circulation, sample the first 1,000 assigned branches in
name and ID order and return up to 100 rows. Recheck current permissions
and assignments for each run and download. Private revisions and transfers
retain the column selection, order and filter. Reopening resets the threshold
to one year before today and the integer parameter to zero. No patron details,
categories, identifiers, threshold dates or results enter the definition.
Keep the source out of handwritten SQL and inventory operations.

### Ordered amount by fund in Report Studio

Choose **Ordered amount by fund** in Report templates and select a budget.
A literal, case-insensitive fund code prefix is optional. The result lists
each eligible fund in code order, including zero balances. The last row
sums only the displayed funds, before formatting to cents. Narrow the prefix
when over 100 funds match. Neither preview nor CSV returns a partial total.

Use the direct ordered amount from [fund use](../acquisitions/budgets.md)
for each fund in the library's currency. Count each unreceived, uncancelled
order line once, including lines of open baskets. Apply the configured tax
basis and price rounding before multiplying by quantity. Equal amounts from
different lines count separately. Never join copies or roll a child into its
parent. Add the adjustments of open invoices that encumber, charged to the
fund, as the budget page does ([receiving](../acquisitions/receiving.md), item 8).

Require staff and Studio access and one of the existing budget permissions
(`budgets`, `funds`, `all_funds`). Apply the fund use rule without a claimed
desk before reading its costs. Check assignments again before delivery.
CSV additionally needs `report_export`. The fixed report exposes no titles,
vendor, staff or line details. It does not register a staff SQL source.

### Edit fund balances

The block source `fund_orders_v1` (version 103) retains one row per permitted
fund. Existing definitions keep their selected columns and filters. New
templates offer `fund_code`, `fund_name` and four monetary fields.

| Field | Meaning for this fund |
| --- | --- |
| `allocated_amount` | Its own allocation, including zero |
| `ordered_amount` | Direct charges on outstanding lines and encumbering adjustments of open invoices, as above |
| `spent_amount` | Direct charges on received lines at the unit price under the same tax and rounding rules, plus invoices' shipping costs and the adjustments of closed invoices |
| `available_amount` | Allocation less direct ordered and spent amounts, including overdrafts |

Cancelled lines contribute nothing. Keep subtree totals separate. Invoice shipping
costs and adjustments count as on the budget page, never rounded. Parent allocations
can include child allocations, so summing balances across the hierarchy can
double count money. The editor provides no such sum.

Compare any monetary field with the shared parameter. To show overdrawn
funds, filter for available amounts below zero. Use the budget form's local number rules (zero
through 999999999999.999999, up to six decimal places). Compare unrounded
totals in millionths, including totals beyond the range of a single price.
The preview and CSV, TSV, JSON, ODS and XLSX downloads carry exact decimal
text with a point and six fractional digits. Each row represents one fund.
Keep a negative amount’s minus sign in delimited downloads. Protect text
such as fund names against spreadsheet formulas. Use the fixed report for
the grand total of outstanding orders.

Apply the same grants and 100-fund limit before evaluating block predicates.
Select the budget for each run. The optional prefix, budget, amount and
results stay outside saved and transferred definitions. Check budget access
for templates, imports and the entire private revision chain. Reject mixed
sources, inventory operations, handwritten SQL and SQL conversion.

## 2. Koha origins

- `reports/issues_stats.pl` (circulation by branch and category over a period), `reports/catalogue_stats.pl` and `reports/catalog_by_itemtype.pl` (collection by call number and type), and `reports/borrowers_stats.pl` (patrons by category and branch, active with a checkout since a date).
- The `statistics` table (category stored on each transaction) and `borrowers.lastseen`.

## 3. Parity

`livre` (reports are outside the areas requiring parity). Evidence includes:

- **Unit.** Tests in `elzevir-domain::labels` (main class) and `elzevir-app::reports` (period).
- **Store.** `crates/elzevir-store/tests/checkout.rs` performs checkouts and check-ins and compares each report with direct table counts (monthly checkouts and returns and items that have not been withdrawn). It also checks a return without history still counts under its category and checks active patrons since April and since March.
- **Server.** `crates/elzevir/tests/patrons.rs` checks the page, navigation link, patrons, collection CSV, circulation total, and rejection of a reversed period.

## 4. Edge cases

1. A patron who does not retain history checks an item in. The closed checkout loses its patron and still counts under the category and branch.
2. A period with no activity shows only a zero total row.
3. An item without a call number goes to "no class."

## 5. Deviations

- Koha's `borrowers_stats.pl` counts only patrons with a closed checkout (`old_issues`) since the date as active. Elzevir also counts open checkouts.
- Koha builds reports with free-form filters and cross-tabs (row × column). Elzevir supplies these three predefined reports. They exclude free-form SQL.

## Report model

> Status: `RS1-01`, `RS1-02`, `RS1-08`, `RS4-01`, and `RS4-02` ([doc 03](../../architecture/03-reconstruction-strategy.md), "Report Studio: phases R1 to R4"). Basis: [ADR 0027](../../adr/0027-compiled-report-queries.md), decision 2. Every report of blocks over the catalog, the loans, and the patrons reads it. So does every report written in SQL since `RS7-02` ("Relations for SQL"). Those that add up circulation, patrons, or funds, and those written in SQL before, keep the sources of "Reporting Studio".

The report model is one declaration, in `elzevir_app::reports::model`, of what a report can read. The compiler of block reports (`RS1-03`) takes every identifier of a query from it, so no text written by an operator can become part of a statement.

1. **Entity.** What one row of a report is. Each has a stable name, a label in both languages, the domain that owns it, the scope of its rows, and its fields and relations. The catalog entities are named after their BIBFRAME class, or, for a subject, after the property that leads to it: `item`, `instance`, `work`, `hub`, `agent`, `subject`. `branch` is a registry of the library. `course_period`, `course_item`, and `course_entry` are of the courses ("Courses in a report"), and `interlibrary_request`, `interlibrary_ask`, and `partner_library` of the loans between libraries ("Requests between libraries in a report"), and `article_copy` of the copies of articles ("Copies of articles in a report"). `loan` is of circulation ("Loans in a report"), and so are `hold` ("Holds in a report"), `account_line` ("Accounts in a report"), and `transfer` and `notice` ("Transfers and notices in a report"); `patron` and `patron_field_value` are of the patrons ("Patrons in a report"); `subscription` and `serial_issue` are of the serials ("Serials in a report"); `vendor`, `budget`, `fund`, `basket`, `order_line`, `invoice`, and `suggestion` are of the acquisitions ("Acquisitions in a report").
   - A row can also be one entry of a list: `contribution`, `identifier`, and, for a Work, `work_subject`, `work_language`, and `work_relation`. It is identified by the record it belongs to and its position there, and rows follow in that order.
2. **Scope.** The rows an operator may read: every row of the institution, or only those of the branches granted to the operator for reports. The catalog is open to the institution, as its projections already declare ([LGPD](../circulation/lgpd.md), item 31): an Item has a home branch, but a catalog report is not narrowed by it unless the author asks. A loan belongs to branches. An entity can also ask for a permission of its own, without which none of its rows is read, by any way: a loan asks for the one that operates the desk, and a patron for the one that sees patrons. When any of several opens it, as the budgets, a refusal names the first. Of the funds of Acquisitions, only those the account may use are read. Some rows only say something of another, as an additional field of a patron: whoever reads that patron reads them there, and on their own they are those of the patrons the account may read.
3. **Field.** A name, a label, a type, whether a row can have no value, and who may see it. The types are identifier, whole number, text, call number, day, money (cents), price (millionths, shown and compared to the cent), day with its time, yes or no, coded value, and a value of a fixed list.
   - A missing text and an empty text are the same answer.
   - A call number is a text that follows the shelf: the one of an Item, and the classification of a Work.
   - The publication year is the year found in the date as written, by the rule of the catalog search: "c1998" and "[1998?]" are 1998. A date with no year has none.
   - A day is written `YYYY-MM-DD`. An imported acquisition date may hold another text; it is shown as written and is no day, as in the catalog search ([advanced search](../catalog/advanced-search.md), item 47).
   - A day with its time is read on the library's clock, as it was when it was written. It is shown and sorted to the second and compared by its day.
   - Yes or no is no for zero and yes for any other number, as `inventory_v1` does with the withdrawal code.
   - A coded value is a number the library names in a list of its own: a circulation policy, a shelving location, a collection, a classification scheme, a thesaurus, or an Item status. An Item status of zero is no status, so the value is missing.
   - A fixed list is one the product defines, whose names are interface text in both languages: the class of an Agent and of a Subject, the type of an identifier and of a relationship between Works, and the content and the carrier of an Instance. The types of an identifier and of a relationship are also offered by their BIBFRAME class and property.
   - The content and the carrier are what the catalog shows beside a title (text, audio; print, disc), by the same rule, from the classes and the RDA statements of the Work and the Instance. A record that says neither has none.
   - The ISBN and the ISSN of an Instance are the first of each in the record. The others are rows of the Identifier entity.
   - The notes of an Item are the two its form has ([item batches](../catalog/item-batches.md), item 19). A note of any other type is neither.
   - A number or a yes or no can be computed from the rows that belong to this one: how many Items a Work has, whether an Agent is credited anywhere. Each row counts once, whatever the way to it. Withdrawn Items are counted, and also apart. A count takes the rows of every branch, because it is a fact of the record it is on: how many times an Item was lent is the same for whoever asks.
   - "First on the record" is yes for the entry with the lowest position in the list, whatever the filter leaves out.
4. **Who may see a field.** Whoever may open the entity; or only an account with one more permission; or, for personal data of a patron, only an account with a permission that sees patrons. The declaration has no way to mark a field as personal without naming the permission it needs. A personal field has no value in a row that was anonymized, whatever its columns still hold. No field of the catalog is personal. The staff note of an Item needs the cataloguing permission, as the form that writes it does.
5. **Relation.** A link to at most one row of another entity: an Item's Instance, home branch, and current branch; an Instance's Work; a Work's Hub and main entry. It never multiplies rows, so columns, filters, and groups may follow it freely. What it leads to can be part of the row, and then it is read with the row, whatever its branch: the patron of a loan.
   - The main entry is the Agent of the Work's first contribution marked as primary, in the order of the record. A Work without a primary contribution has none: no other contributor takes its place ([authorities](../catalog/authorities.md), item 21).
6. **Link to many rows.** A Hub's Works; a Work's Instances, contributions, subjects, languages, and relationships; an Instance's Items, identifiers, holds, order lines, and suggestions; an Item's loans, the courses that set it aside, and the requests of partners it was sent for; a partner's requests, and the times it was asked, as a request's; the Items and the titles of a period of a course; a branch's movements and patrons; a category's patrons; a patron's loans, holds, account lines, and additional fields; a budget's funds; the order lines of a fund and of a basket; the contributions of an Agent; the Works with a subject. No column, sorting, or test of one field can follow it. A filter asks whether some of its rows pass, and a computed field counts them. A column of the author measures them or joins one of their fields in one text ("Report definition", item 3).
7. **Fields offered.**

   | Entity | Fields |
   |---|---|
   | Item | identifier, barcode, inventory number, call number, copy number, circulation policy, shelving location, collection, acquisition date, day last seen, price, replacement price; lost, damaged, withdrawn, and not for loan, each as yes or no and as the library's own status, the first three with their day; restricted; public note, staff note; on loan, times lent |
   | Instance | identifier, title, edition, place, publisher, publication date as written, publication year, extent, series statement, ISBN, ISSN, content, carrier, hidden from the OPAC, number of Items, withdrawn Items, has Items |
   | Work | identifier, preferred title, classification and its scheme, summary, audience as written, number of Instances, number of Items, withdrawn Items, has Items |
   | Hub | identifier, title, number of Works, of Instances, and of Items, withdrawn Items, has Works, has Items |
   | Agent | identifier, heading, class, credited on a Work |
   | Subject | identifier, heading with its subdivisions, class, thesaurus, uncontrolled, used on a Work |
   | Contribution | position, role from the vocabulary, role as written, main entry |
   | Subject of a Work | position |
   | Language of a Work | position, language, its code, first on the record |
   | Relationship between Works | position, type, BIBFRAME property |
   | Identifier | position, type, BIBFRAME class, value, qualifier, first on the record |
   | Branch | identifier, name, address, phone, e-mail, web page, one of the operator's report branches |
   | Patron category | identifier, name |
   | Loan | see "Loans in a report" |
   | Circulation movement | see "Circulation movements in a report" |
   | Patron, additional field of a patron | see "Patrons in a report" |
   | Hold | see "Holds in a report" |
   | Account line | see "Accounts in a report" |
   | Transfer, notice | see "Transfers and notices in a report" |
   | Subscription, serial issue | see "Serials in a report" |
   | Vendor, budget, fund, basket, order line, invoice, purchase suggestion | see "Acquisitions in a report" |

8. **What holds the model together.** Tests compare it with the migrated schema: every table, column, and link exists with the declared type, and a value is optional exactly when the column can be empty. A column of these tables that no field or relation offers must have its reason written in the test, so a column added to the catalog is not forgotten by reports in silence. Another test compares the fields with the declaration of personal data (`data/elzevir/personal-data.json`): a personal column that is not marked as personal fails, and so does a mark on a column that is not personal. A third finds every label in both languages, and no two alike in one entity.
9. **What it can already answer.** The eight reports of the [acceptance corpus](report-acceptance-corpus.md) that phase R1 delivers, and those of loans and patrons as they come, are written as definitions in a test, which runs each over a small fictional library and compares every line.

## Report definition

> Status: `RS1-02`, `RS1-07`, `RS2-01` to `RS2-05`, and `RS4-06`. Basis: [ADR 0027](../../adr/0027-compiled-report-queries.md), decision 3. The editor of the Studio saves version 1 until it changes, and version 1 stays readable forever; a definition file brings version 2 ("Report questions", item 9).

A definition is what the author of a block report wrote. Format version 2, read by `elzevir_app::reports::definition`, names what one row is and then says what to show, which rows count, and how many lines of the result to keep.

```json
{
  "version": 2,
  "entity": "item",
  "questions": [{"name": "since", "title": "Not seen since"}],
  "show": {"rows": {
    "columns": [
      {"field": "barcode"},
      {"field": "instance.work.title", "title": "Title"}
    ],
    "order": [{"by": "call_number"}]
  }},
  "filter": {"any": [
    {"where": {"field": "last_seen", "is": "missing"}},
    {"where": {"field": "last_seen", "is": {"less": {"question": "since"}}}}
  ]},
  "limit": 200
}
```

1. **Telling the formats apart.** `version` is the format and nothing else. In version 1 the same number chose the source, and 2 meant Items with their Work and Hub, so the number alone does not tell. A definition with an `entity` is of this format; one without it is of version 1. Neither reader accepts the other's text.
2. **Field.** The relations that lead to it from the entity of the report, then its name, with dots between them. Every part is a name of the report model; anything else is refused where it is written. After the check a field is its declaration in the model, not a text, and the compiler accepts nothing else.
   - **Part of a day.** A field that is a calendar day leads to its parts as a relation leads to a field: `last_seen.month`. They are fields wherever a field goes, so a report can have checkouts by year and month, or the weekdays only.

     | Part | What it is | Shown as |
     | --- | --- | --- |
     | `year` | the year | a number |
     | `month` | the month of its year | its name and the year |
     | `week` | the week, from Sunday for everyone, whatever day their calendars start on | its first day |
     | `month_of_year` | the month whatever the year | its name |
     | `day_of_month` | the day of the month | a number |
     | `weekday` | the day of the week | its name |

     The day itself is the field with no part. A month and a week are compared with days, and any day stands for the one it is in: "the month is that of 15 March" and "the month before this one" (`{"month": -1}`) both work. A part with a list of names is answered by picking from it. A text that is no day of the calendar has no parts.
   - **One field in the absence of another.** A bar gives what to read when a row has no value there, up to four fields in all: `call_number|instance.work.classification`. It is one field wherever a field goes: a column, a level of sorting, a group, a measure, a test. All must have the same type, identifiers must be of the same entity, and a month or a week goes only with its like. A field after one that always has a value would never be read and is refused. A day that is not of the calendar is a value, so nothing stands in for it.
3. **What is shown.** The rows, or a summary of them, never both.
   - Of rows, the columns: each a field and, if the author wants, a heading of up to 100 characters. The same field cannot be a column twice.
   - A column can also say what a list of the row comes to, with one line for each row whatever the size of the list: `{"list": {"of": "contributions"}, "read": {"joined": "agent.heading"}}`. The list is named and filtered as in a test of a list (item 4), questions included. What is read of it is a measure, as in a summary, or one of its fields joined in one text, in the order of the list, each value once, with "; " between them. A text, a call number, a coded value, a number, and an identifier can be joined; a day, with its time or not, an amount, a yes or no, and a class of the product cannot, because the page writes them in the words of its language. Its heading is the name of the list, then of the field or the measure.
   - Of a summary, the groups, which are columns, and the measures, each with a heading if wanted. Without groups the summary is one line, even when no row counts. Rows with no value in a group form a line of their own. The lines follow the order the author gives, and then the groups in theirs (item 7).
   - A measure reads the rows that have a value in its field: how many, how many different values, the sum, the mean, the least, the greatest. Sum and mean are of numbers and amounts, least and greatest also of days, with their time or not; an identifier or a coded value has only the first two. The same measure cannot be asked twice.
   - A summary can keep only some of its lines, by what they measure: `"keep": {"where": {"field": {"count": "id"}, "is": {"more": {"number": 5}}}}` shows the subjects with more than five Works. It is written as a filter (item 4), with "all", "any", and "not", but each test is of a measure, which does not have to be shown, and there is no list to test. A count is compared with a number, and any other measure with what its field is compared with. A measure of nothing is missing; a count never is. The filter of the report chooses rows before they are put together, and this one chooses lines after.
   - A count or a sum can be shown as a percentage: `{"of": {"count": "id"}, "share": true}`, alone or beside the measure itself. It is of every row the filter of the report lets in, so a line has the same percentage whether or not others are left out, and all of them together come to 100. The other measures have none, because their parts do not come to their whole. Sorting by it is sorting by its measure.
   - **Totals.** With `"totals": true` a summary ends with what its lines come to: the sum of counts and sums, the least and the greatest of all, and the mean of all the values, not of the means. A count of different values has none, because a value in two lines would count twice. The percentages of the ten most used subjects add up to the part of the whole they are. Without groups there is one line, which is its own total.
   - **Rows by columns.** `"across": "instance.content"` gives a summary one column for each value of a field, as main classes down the side and kinds of content along the top. The groups and the measures of the whole line come first, and then every measure of the rows of the line that have each value. There is a column for each value found in the rows the filter lets in, in the order of the field, and one for the rows that have none, so the counts under them come to the count of the line, except when lines are left out. A count of nothing is 0, and any other measure of nothing is empty. A percentage is still of the whole report, and a total is that of its column. The field cannot be one of the groups. What a line needs to stay, the order, and the limit are about the whole line.
   - **Chart.** `"chart": {"draw": "bars", "measure": 1}` draws a summary as well as listing it: `bars`, `lines`, or `shares` of one of its measures, by its place from 1. A chart needs at least one group, and a measure that is a number or an amount; the earliest day of a line has no size to draw. `shares` are of a measure shown as a percentage, because the parts it draws are the percentages of the table. `"series": "group"` draws a series for each value of the last of several groups, and `"series": "across"` one for each value that is a column. A report of rows has no chart ("Report chart").
   - Of rows, the author says which columns are added up, by their places from 1: `"totals": [3]`. A number, an amount, and a column with how many a list has, or the sum of it, can be; any other is refused.
4. **Filter.** Groups where all the parts, or any part, must be true, the denial of a part, tests of one field, and tests of a list. Each part is true or false for a row, never unknown: a row with no value fails every test except "missing". So "the location is not the reading room" does not show an Item without a location, and the denial of "the location is the reading room" does. Version 1 left it out of both (item 11).
   - A test of a list names a link to many rows, after any relations that lead to it, and is true when some row there passes the conditions given, all in the same row: "some contribution whose Agent is this one and whose role is translator". Its conditions name their fields from the entity of the list. Without conditions, any row will do. "Has none" is its denial.
   - A test of a measure of a list compares what its rows come to: `{"measured": {"list": {"of": "movements"}, "measure": {"count": "kind"}, "is": {"more": {"number": 10}}}}` is true for a branch with more than ten movements. The list is named and filtered as in any test of a list, and the measure and its tests are those of the lines of a summary (item 3).
5. **Tests.** Equal, different, less, at most, more, at least, one of several values, starts with, contains, missing, present, yes, no.
   - Text is compared with text, a day with a day, and an amount with an amount in cents. A day with its time is compared by its day, so "at most 10 March" takes the whole of it. Identifiers, coded values, and values of a fixed list are compared by number, and so is a yes or no, where yes is 1 and no is 0, because version 1 compared them with its one number.
   - Equal, different, and one of several compare a text as it is written.
   - "Starts with" and "contains" are only for a text, and look for it without accents, capitals, or repeated spaces, as the search of the catalog's lists does: "acao" finds "Ação". A text that has nothing left to look for is refused.
   - Less, at most, more, and at least compare a text by the order its field sorts by ("Report query", item 8), so a range of call numbers is a stretch of the shelf: from 800 to 869.9 takes 869.12.
   - A day can be counted from the day of the run, in the time zone of the library: so many days after or before it (`{"today": -30}`), or the first day of its month or its year, or of one so many months or years away (`{"month": -1}`, `{"year": 0}`). "Last month" is at least the first day of the month before, and less than the first day of this one. The furthest is 100 years.
   - "Missing" and "present" are refused on a field that always has a value, and "yes" and "no" on a field that is neither.
6. **Question.** Something asked each time the report runs. The author gives a name and, if wanted, the words shown. The kind of answer, and whether there can be several, come from the fields the question is compared with. A question that would need two kinds of answer, that no filter uses, or that a filter uses without asking, is refused. The filter of a list in a column and that of the lines of a summary count as one. How each kind is asked is in "Report questions".
7. **Order and limit.** Rows are sorted by up to 8 levels, each on a field that may or may not be a column, smallest or earliest first unless the author says otherwise. Rows that tie follow the identifier of the entity, so two runs over the same data give the same order. A column over a list has no name, so it is sorted by its place among the columns, from 1: `{"by": {"column": 3}}`. A measure is sorted by its size and a joined text as a title is.
   - A summary is sorted by its own groups and measures, also up to 8 levels: `"order": [{"by": {"measure": {"count": "id"}}, "descending": true}]`, or `{"by": {"group": "subject.heading"}}`. A level that the summary does not show is refused, because nobody could see what the lines follow. Lines that tie, or all of them without an order, follow the groups from the first to the last, so the lines of a ranking are always the same.
   - With a limit, a summary in the order of a measure is a ranking: the ten most used subjects are the first 10 lines, the largest count first. Lines that tie with the last one kept are not added, and which of them stay is decided by the groups.

   The limit is the number of lines to keep, from 1 up; without it the report has them all.
8. **Limits.** A definition has at most 8,192 characters, the size of a revision in the library; 64 columns, or groups and measures together; 100 columns for the values of a field, all measures together, which only the run can count; 16 questions; and filters of 96 parts in all, 12 levels deep, enough for the largest filter of version 1 after its conversion. A longer list of values is an answer to a question, not part of the definition.
9. **Refusal.** The check stops at the first mistake and says what it is and which field, question, or title has it. The text the operator reads comes with the screen that uses it.
10. **Opening version 1.** A stored revision is never rewritten. It is converted each time it opens, by a pure function, and is saved as version 2 only when its author saves it again. The result has the same rows and the same measures for the same number asked. The number becomes one question, named `value`.
11. **What the conversion takes care of.**
   - A denial. In version 1 a comparison with a missing value was unknown, and so was its denial, so the row was left out of both. The conversion carries each denial down to the comparisons and uses the opposite one, which leaves the row out as well.
   - A membership, such as "has any of these subjects", becomes a test of a list, on the Work or Instance the row belongs to. A pair, such as an Agent in a role, stays on one entry.
   - A role, a language, or another coded value was shown as a number and is now shown by its name; the filter still compares the number.
12. **Reports by branch.** The definitions that add up movements or patrons by branch (sources 101 and 102) become the list of the branches granted to the operator, in the order of their names, with a column over a list for each count, and a test of a measure of a list for each condition. The days and the date a patron is active from, which version 1 was given beside its number, become questions, and only those that the columns or the filter use are asked. Each count keeps the name it had. Two things change. Counting patrons now asks for the permission to see them, as every report about patrons does, and not only for the desk; the [fixed report](#registered-and-active-patrons-in-report-studio) still opens with the desk alone. And a period can be longer than 366 days. A definition version 1 itself refuses is refused.
13. **Templates.** The 41 templates still write version 1 or SQL. A test converts every one, the one written in SQL by way of its blocks.
14. **An upgrade and a restored backup.** A library that an older program left, in its place or in a backup that program made, opens with every report it had, with its revisions, favorites, categories, and shares, and each one runs. Its blocks give the lines they gave, and its SQL still reads its sample. A restored backup has the reports of the institution and the schedules as they were on the day of the backup. A schedule goes on to its next day, and the day it had already run does not run again. A result whose validity ended since the backup was made is not listed and does not open, and the daily run deletes it. What ran after the backup is not in it.

## Report query

> Status: `RS1-03`. Basis: [ADR 0027](../../adr/0027-compiled-report-queries.md), decisions 1 and 4. The executor is "Report run".

`elzevir_app::reports::compiler` turns a checked definition, the answers to its questions, and what the account may read into two SQL statements and their values: one reads the lines of the report, page by page, and one counts them all. It is a pure function.

1. **What the statement is made of.** Every name in it (table, column, relation) comes from the report model, and its shape comes from the structure of the definition. Every value, whether written in the definition or answered at run time, is a parameter. Headings and the names of questions are not in the statement. A property test draws any report the model allows, changes every value, heading, and answer in it, and finds the same statement; a fuzz target does it from any text, also for a report with the values of a field as columns and for one that is kept.
2. **Answers.** One list of values for each question, in the order of the questions, each value of the kind the question asks for. A question that takes one answer refuses none or several. A question that takes several accepts none, and then no row passes its test.
3. **A list of values is one parameter**, whatever its size. A pasted list of 1,000 barcodes neither changes the statement nor meets the database's limit on parameters.
4. **Relations.** Each relation is joined once, however many fields use it. A relation that may lead nowhere never removes a row: the Item of a Work without a Hub stays, with the Hub's fields empty.
5. **What a cell holds.** Text, or nothing when the text is empty; a day as it is written, even when it is not a day of the calendar; the name of a coded value, or its number when the library has not named it; for a value of a fixed list, its number, which the screen names. A count of a row that is not there is nothing, not zero, and so is the list of one. A joined list with no value is nothing, and a count of an empty list is zero.
6. **What passes a test.** What item 4 of the [report definition](#report-definition) says. A day compares only when it is a day of the calendar: "2023" is present and is neither before nor after any day.
7. **Same rows as before.** A test runs the filters version 1 offers on each of its fifteen catalog sources, plain and denied, on today's engine and on this one over the same fictional catalog, and compares every row. Another asks the questions of the old population tests of a catalog of more than 1,000 rows of each kind, more than the old sample held, and compares lines and totals with statements written by hand.
8. **Order.** By what the author asked for, then by the identifier of the entity. Rows with no value come first, and last when the order is turned. A coded value is sorted by the name shown. A summary follows the order of its author, and then its groups. A measure of a line with no value to measure is absent and sorts as such. A text or a name is sorted as the lists of the catalog sort a title, without regard to accents, capitals, or punctuation; a call number, as the inventory lists the shelf. Two different texts in the same place stay apart, in a summary too.
9. **Limit and pages.** The limit is the end of the last page, and the total never passes it. The total joins only what the filter and the groups need. The totals of the columns are read with it, in one statement over the very lines of the report: all of them when it has no limit, without sorting, or the first ones in their order.
   - A day is read as it is written, and what is written is the day in the time zone of the library, so its week and weekday are the library's on both sides of a change of its clock. A month and a week are held as their first day and follow the calendar; months and weekdays whatever the year follow their numbers, January and Sunday first.
10. **Summaries.** Rows fall into the same line when they have the same value, not the same name: two values the library named alike stay apart. A measure counts a row once, because no relation multiplies rows. Measures by size, and the sum and the mean, leave out a day that is not one of the calendar. The lines a summary keeps are chosen before the limit and are the ones the total counts. What a percentage is of is read apart, once, whatever the lines.
   - **Values across.** The values are read first, by a statement of their own, and each is then a parameter like any other, so the shape of the statement follows how many there are and never what they are. The rows that pass are set down once with their value across, and so is what each percentage is of: more columns read no table again.
11. **Branches.** A row of an entity that belongs to a branch is read only when the account has that branch granted for reports. This holds wherever the entity is: the rows of the report, the end of a relation, a list in a filter or in a column, and what a count adds up. A row in reach that points to one out of reach stays, and shows nothing of it, unless the model says that what it leads to is part of the row. An account with no branch granted gets no row of such an entity. A row can belong to more than one branch, and any of them granted is enough. No entity of the catalog belongs to a branch, by its owner's declaration, so the tests declare it for six of them and look at every table of any report drawn; loans are the first real one.
12. **Permissions.** A report that uses a field the account may not see is refused, naming the field and the permission, also when the field is only in the filter, the order, or a measure. So is one that reaches an entity that asks for a permission the account does not have, naming the entity; a count or a yes or no kept on another entity does not reach it.
13. **Rules lent to the database.** Looking for a text, its order, the order of the shelf, the year of a publication, the main class of a call number, and the content and carrier of a record are rules of Elzevir, written once and used by its other screens. The store lends each to the connection of the run as a function of the texts it is given, so a report never has a second version of them. They read no clock and no table: the day a relative day counts from is given to the compiler, and is a value of the statement like any other.
14. **What they cost.** An index cannot answer them, so such a test reads the rows the rest of the report leaves. A test reads the plan of each: it adds no second pass over a table, and a filter an index answers still uses it. The deadline of the run holds for them too.

## Report run

> Status: `RS1-04`. Basis: [ADR 0027](../../adr/0027-compiled-report-queries.md), decision 1. The page that asks the questions of a report runs it this way ("Report questions"), and so does the editor ("Report in the editor").

`ReportReader::run_report` answers with one page of a report, the number of its lines in all, and what its columns come to when the author asked for totals.

1. **One instant.** The account's permissions and branches, the values that are columns, the page, and the total are read in one transaction, so a loan or an edit made meanwhile never makes them disagree. The next run sees it.
2. **The account is checked on every run.** It must be enabled and hold the staff interface and the Report Studio. A permission or a branch taken away counts from the next run, whatever the screen still shows.
3. **Whole and exact.** The run reads the library's own database, on a connection of its own that cannot write and does not take the place of an ordinary read. There is no sample.
4. **Page.** At most 200 lines, whatever is asked. A page after the end has no line and still has the total.
5. **Deadline.** A run reads for up to 5 seconds. Then it is interrupted in the database, not only abandoned, and refused with the time it had and what to do: give the report a filter when it has none, or a tighter one, such as a shorter period or one branch. The page is not shown without its total, nor without the totals of its columns when the report has them.
6. **Other refusals.** An account that may not open the Studio; an answer that does not fit its question; a field or an entity the account may not see, by name and with the permission it needs. A failure of the database is not a refusal and says nothing about the report.
7. **Runs at the same time.** The Studio keeps its limit of two report jobs at once, held by the screens for every kind of job. A run counts as one, and a third is refused.

## Report questions

> Status: `RS1-05`. Basis: [ADR 0027](../../adr/0027-compiled-report-queries.md), decision 3.

A report can ask something each time it runs ("Report definition", item 6). `elzevir_app::reports::questions` says how each question is asked and reads what was answered.

1. **What it takes** comes from the fields the filter compares it with, never from the author.

   | Compared with | One answer | Several answers |
   | --- | --- | --- |
   | Text | a line of text | a list, one text on each line |
   | A number, or an identifier | a whole number | a list of whole numbers |
   | A day | a date | a list of dates, each `YYYY-MM-DD` |
   | An amount | an amount as the language of the interface writes it, not negative | a list of amounts |
   | A coded value, a value of a fixed list, or a branch | one of the list, by name | any of the list, by name |
   | A yes or no | yes or no | yes, no, or both |

   A question compared with fields of two different lists has no list to choose from and takes the number, as version 1 did.
2. **What the lists offer.** Every value of the library's list, in the order of its names without regard to accents or capitals, none left out. A name the field would not show, such as a language code that is not three letters, is not offered.
3. **Its words.** The author's title, or the name of the first field it is compared with, or of the measure of that field.
4. **Reading.** Spaces around an answer are left out, and so are the blank lines of a list. A value repeated in a list counts once. A list has at most 10,000 values.
5. **Refusals.** An empty answer, a value of another type, a number that is not in the list offered, two values where one is asked, or a list over its limit. Every question is read, so all the mistakes are said at once, each at its field, with the line of the first wrong value of a list. The report does not run.
6. **Bound.** An answer is a value of the statement, never part of its text, and a list is one value whatever its length ("Report query").

7. **The screen.** `/equipe/relatorios/estudio/{id}/rodar` asks the questions of a report of the operator's library and, once they are answered, shows its lines under them ("Report result"). The answers stay on the page to be changed and run again. It is a form of plain HTML and needs no script. A report shared with the operator is asked and run the same way at the address it is received. A form that brings answers with the field `fill` shows the page with them filled in and runs nothing: the card of the assistant opens a report this way ([assistant.md](../interface/assistant.md), section 5.17).
8. **Which reports.** Any report of blocks that opens in format version 2, so one of version 1 too. The library and the received reports lead there for a definition of version 2, which the form editor cannot show; one of version 1 opens in the editor, which runs it too. What has no version 2 yet goes to the form editor.
9. **How a definition of version 2 gets in.** From the block editor ("Page of the block editor"), or by its definition file. A file is checked and opens in the block editor, not saved yet, so its title can be changed first. It can be downloaded, shared, and marked like any other, and its revisions are listed. It is changed and copied in the block editor.
10. **What is kept.** The run is listed under "My recent runs" with the report and its revision, and shown only once it is noted. The answers are kept nowhere.
11. **When it does not run.** The page says why, with the answers still on it: stopped by the deadline, with what to narrow; a field with more values than there can be columns, with how many there can be; a field that needs a permission, with both; an account that lost the Studio; two reports running already; a report changed meanwhile; answers over 512 KiB.
12. **How a line reads.** A heading is the author's, or the name of the field after the relation that leads to it, because an Item has two branches; a field with another read instead has both names. Amounts and days are written as the language writes them, a day that is not one of the calendar as it is stored, yes and no in words, a class of the product by its name, and a term of BIBFRAME as the ontology has it. No value is an empty cell. A column for a value has its name, "No value" for the rows without one, and then the measure when there are several.

## Report result

> Status: `RS1-06`.

The lines of a report, on the page that asks its questions.

1. **A page of it.** 50 lines, or 20, 100, or 200 as the operator picks, with the number of lines of the whole report, which page it is, and how many there are. Nothing is a sample and nothing is cut without being said. If lines went away meanwhile and the page asked for is past the end, the last page is shown.
2. **Sorting.** The heading of a column sorts the report by it, smallest or earliest first, and again for the other way round. Lines that tie follow the order the author gave. A class of the product follows the order of its list, not of its names. The whole report is sorted, not the page, and it goes back to its first page. The saved report does not change. The order stays when the operator goes to another page, changes the size of the page, or downloads the file.
   - The headings of a summary sort it too, by a group or by a measure, so the largest count is two presses away. A summary without groups is one line and has none. The columns of the values of a field do not sort: the lines follow what is measured over the whole of each.
   - A report that keeps only its first lines has no such headings: another order would keep other lines.
3. **The same answers.** Pages and headings use the answers the report ran with, not what was typed over them since. Only **Run report** takes new ones.
4. **Address.** The page, the order, and the answers are sent in the form and are not in the address, unlike other lists ([interaction patterns](../interface/interaction-patterns.md), 1.1): a pasted list does not fit there, and an address stays in the browser's history and in logs, where an answer may not.
5. **Each page is a run**, checked, limited, and noted as one ("Report run").
6. **Its branches.** A report that reads what belongs to a branch says which branches it read, by name, and who grants them, also when it has no line. An account with none reads that nothing is counted for that reason ("Report branches").
7. **Totals.** The last row of every page says what the columns of the whole report come to, not those of the page, and is called "Total of the report" in its first empty cell. It stays last in any order.

## Report chart

> Status: `RS5-01`.

A summary whose author asked for a chart ("Report definition", item 3) shows it over the table of its lines. The server draws it: there is no chart library and no script, and nothing of it is an inline style, so the security policy of the staff pages stays as it is.

1. **The lines it draws** are the first ones of the report in the order of the table, whatever page the table is at, read at the same instant ("Report run"). Pressing a heading sorts both. A line of totals is not drawn.
2. **The same numbers.** Each name and each value is written by what writes the cell of the table, so an amount, a month, or a mean reads the same in both. The chart computes lengths and places only, and no number of its own is shown, but for the rest of item 5.
3. **Bars.** One bar for each line, side by side with its name and its value in words. All start from zero. A value under zero goes the other way.
4. **Lines.** One point for each line of the table, in its order, joined from one to the next. When the lines follow the days, the months, or the numbers of their one group, the points are as far apart as those are, so a month with no line leaves its space; otherwise they are at equal distances. Zero, the greatest value, and the least one when it is under zero are written beside it, each at its height. A line with no value has no point, and nothing is joined across it.
5. **Shares.** One strip for each line, all of the same length, which stands for every row the filter of the report lets in, filled as far as its percentage. When the lines drawn do not come to the whole, because of a limit, of lines not kept, or of more lines than the chart draws, a last strip says the rest. It is written strip by strip and not as a circle: a length is compared more exactly than an angle, each part has its name beside it whatever the size, and nothing depends on color. A percentage under zero, which an amount can have, is no part of a whole: the page says that there are no shares to draw.
6. **How many.** At most 40 bars or strips, or 200 points. When the report has more lines, the chart says how many it draws and of how many, and how to have the ones wanted: sort the report, or keep its first lines. Nothing is left out in silence.
7. **Several groups.** The name of a line is that of all its groups, as `Main library · Adults`, unless the author asks for series. A series is a value of the last group, drawn over the others, or a value that is a column of the table.
   - Bars and strips of the same group stand together under its name, each beside the name of its series. In lines, each series is a line of its own, with a key: its points have a shape that no other has, besides a color. A combination the table has no line for has no mark, and nothing is joined across it. Two values the library named alike stay two.
   - At most 6 series are drawn as lines, because more shapes are not told apart; the chart names the field and says that the table has the others. Bars have their names written, so all their series fit in the 40, whole groups at a time when the series are columns.
   - The 6 colors were computed to stay apart in the common kinds of color blindness, in the light and the dark theme, with a contrast of 3 to 1 or more.
   - Series are not stacked one over the other as Koha can: only the first would start from the same place and be compared. What stacking shows, the parts of a whole, is what the shares show.
8. **For who does not see it.** The chart is one image to a screen reader, named by what it measures and by which groups, and the name says that the numbers are in the table under it. Nothing is said by color alone. A point says its name and value when the pointer is over it, and the table has them for everyone.
9. **Where it is.** On the page that runs the report and beside the blocks. A file has the table and no chart, as in Koha.
10. **From Koha.** Koha draws in the browser, with the C3 library, the page of lines shown or, after running the report again, all of them (`koha-tmpl/intranet-tmpl/prog/js/charts.js`, `includes/chart.inc`). The type and the columns are picked each time and kept nowhere. Here the author picks them once, they are saved with the report, and lines and chart come from one run. Koha's pie is the shares of item 5, and its bars, upright or not, are those of item 3, where a long name fits. Its box to leave out the last line is not needed, because a total is never drawn. Koha can also put any columns in one chart, some as a line, and save the chart as an SVG file. Here the series of a chart are of one measure, because two measures have two scales, and one axis for both would compare what is not comparable; two measures are two reports, each with its chart. The chart leaves the system by printing the page, because the numbers go in the files.
11. **Proof.** A test compares, for one run, each name and value of the chart with the table and with each file.

## From a number to its rows

> Status: `RS5-02`.

In a summary, each number opens the rows it is made of: a cell, a value across, and a total.

1. **What opens.** Pressing the number opens another tab, so that the report stays as it is. The tab has the rows as a report of their own, run at that moment, and says what they are of in the words of the report: `Branch: Main library · Copies`. A zero, and a cell with nothing, open nothing. The report itself is unchanged, and so are its files.
2. **How many.** The rows are those the filter of the report lets in, with the values of the line in its groups and, under a value across, with that value. What the number is decides the list:

   | The number | What opens |
   |---|---|
   | how many | the rows that have a value in the field counted, as many as the number says |
   | how many different | one line for each value, as many as the number says, with how many rows have it. When the field is the number of another record, such as a Work, its title is beside it |
   | sum, mean | the rows that have a value, with it in a column; a sum has its total under them |
   | least, greatest | the rows that have a value, that one first |
   | percentage | the rows of what it is a percentage of |

   The rows are read when the tab opens, at one instant as any run ("Report run"). When the collection changed since the report ran, the list has what there is now, and the report run again agrees with it.
3. **Totals.** A total is of every row the filter lets in, and opens them. In a report that keeps only its first lines, or those that measure so much, it is of those lines: it opens their rows when all the lines are on the page, and otherwise the page says to show more lines per page.
4. **Columns.** What a person knows such a row by, as the barcode, title, call number, and branch of an Item, and before them the groups when the number is of several lines. A column the account may not see is left out.
5. **Patrons.** The rows of loans, movements, holds, account lines, and notices have the name of the patron only for an account that sees patrons; without that permission they open with no name. A number of a report that uses a patron opens only with the permission, asked again at that moment. Each opening with personal data is in the History of the staff account as any run ("Patrons in a report", item 6).
6. **It is a report.** **Open these rows in the blocks** opens the definition as blocks, not saved yet: a column more, another order, a name, and it stays in the library, with its files. What the summary asked of its rows is asked again. A personal value of a patron, such as the name in a group, is never written in the definition: it is one more question, and goes only as an answer, so a report that is kept or shared does not name who it was made for.
7. **What has no list.** Lines of an instant each, as the time of a checkout, because a filter asks for days: no number of such a report is a button, and grouping by the day has them. The same goes for lines of an amount of Acquisitions, which is kept in parts of a cent and asked for in cents: two lines can show the same amount. A line of a date that is not in the calendar, which an import can bring, and a total of more lines than a definition can tell apart (its limits are in "Report definition"): the page says so and what to open instead.
8. **What the page carries.** The definition that ran and the stored value of each group, because two values of a list can have one name. So the rows are those of the report on the screen, also when it was changed or is not saved, and they are read with what the account may read, whatever the page sends.
9. **From Koha.** Koha's statistics wizards show totals with no way to the rows (`reports/issues_stats.pl` and its template), and for a saved report somebody writes the list as another report in SQL. Here every number of every summary has its rows, and nobody writes anything.
10. **Proof.** A test draws reports at random over the whole model and compares every count, each value across and each total included, with the lines of the list it opens, and every sum with the total of its list; another does so for the grouped reports of the [corpus](report-acceptance-corpus.md).

## From a result to a tool

> Status: `RS5-03`, Items, patrons, the change and the deletion of records in batch, and library lists.

A list of Items, of patrons, or of records goes from a report to the tools that work on many of them, without a file or a pasted list.

1. **What can be sent.** A report that lists Items, patrons, Works, or Instances, saved, shared, or still in the blocks, and those behind a number ("From a number to its rows"). A summary is not a list of them: its numbers open one. A report in SQL is not sent.
2. **Where.** **Send the whole result to a tool** offers each tool the account can use:

   | Tool | Takes at a time | Permission, asked by the tool |
   |---|---|---|
   | change or delete in batch ([item batches](../catalog/item-batches.md)) | 1,000 Items | cataloguing, or deleting Items |
   | add to a label batch ([labels](../catalog/labels.md), item 56) | 1,000 Items | cataloguing |
   | change records in batch ([record batches](../catalog/record-batches.md), items 26 and 27) | 5,000 Works or Instances | cataloguing |
   | delete records in batch ([record bin](../catalog/record-bin.md), item 34a) | 500 Works or Instances | deleting records |
   | add to a library list ([lists](../opac/lists.md), item 10) | 5,000 Instances, all a list holds | library lists |
   | change patrons in batch ([patron batches](../circulation/patron-batches.md), item 5) | 20,000 patrons | registering and editing patrons |
   | add to a card batch ([patron cards](../circulation/patron-cards.md), item 35) | 1,000 patrons | seeing patrons, or the desk |

   Koha also changes many holds at once. Elzevir has no such tool yet, and a report that lists holds says so in the same place.

3. **What goes.** Every Item, patron, or record of the report, not only those on the page, in the order of the page, read again at one instant with what the account may read. A report that keeps its first lines sends those lines. The numbers of the records go, so an Item with no barcode is not left out, and no name or card number of a patron leaves the server.
4. **Nothing is lost in silence.** The page says how many go. More than the tool takes are divided in parts, each with its button, so 30,000 Items arrive whole in 30 parts. One page has at most 50,000; past that it says how many are not there and what to do. A label batch holds 5,000 labels, and says itself when a part does not fit.
5. **Patrons.** Only an account that sees patrons has the report ("Patrons in a report"). Each sending writes a line in the History of the staff account before anything leaves: which report, which tool, and which personal fields were read, the number of the record always among them, also when no column is personal.
6. **Nothing is written here.** The tool gets the numbers as if they were typed in it. Its own reading, preview, refusals, confirmation, and History are the ones of any use of it, and its permission is asked again. Without a permission the button is not there, and a request that names the tool is answered on the page of the report, with which permission is missing and who gives it.
7. **A registry.** The tools are a list in one place (`questions/sending.rs`): what each takes, its permission, its limit, and the fields of its form. Removing a line removes one destination and nothing else.
8. **From Koha.** Koha offers its batch tools when a column of an SQL report is called `itemnumber`, `biblionumber`, `borrowernumber`, or `cardnumber` (`reports/guided_reports.pl`, the template's "Batch operations with visible records"), with the lines on the page unless the page is made larger. Here what the report lists decides it, and the whole result goes.
9. **Proof.** Tests compare what the tool reads with the lines of the report, with an order over a column that reads a list, with first lines kept, and with 2,300 Items in three parts. A browser script sends a report to both tools with the keyboard, from a saved report and from the blocks.

## Manager's page

> Status: `RS5-05` (`W4-04`), awaiting N4. Basis: [ADR 0027](../../adr/0027-compiled-report-queries.md), decision 6.

`/equipe/relatorios/painel`, in the hub of reports, for whoever may use the Studio or [run the institution's reports](#running-apart-from-creating).

1. **What it is.** The numbers the library follows, each one the total of a report, with a button that opens that report. The page counts nothing by itself: it runs each report as "Report run" does and shows what the whole of it comes to, so the number on the page and the total of the report it opens are the same by construction, and a test compares each.
2. **Numbers of the product**, in this order. Each is a definition of version 2 that asks nothing; a month is counted from the day of the page.

   | Number | What it counts | By |
   |---|---|---|
   | Items in the collection | Items not withdrawn | home branch |
   | Titles in the catalog | Instances | kind of content |
   | Checkouts this month | checkouts since the first day of the month | branch |
   | Open loans | loans not returned | branch |
   | Overdue loans | open loans past due | branch |
   | Holds in progress | active holds | pickup branch |
   | Holds ready for pickup | active holds waiting on the shelf | pickup branch |
   | Registered patrons | patrons not anonymized | patron category |
   | Owed by patrons | the sum of "Owed" ("Accounts in a report", item 4) | branch that made the line |

3. **What a report shows here.** Of a summary with totals, the total of each measure; of a summary without groups, its one line; of rows, how many lines there are and the columns added up; of any other summary, how many lines there are. No line of a report is shown, only what it comes to.
4. **Pinned by the library.** Whoever has the permission to configure the system pins a [report of the institution](#reports-of-the-institution) to the page, up to 12, and removes any that is pinned. A personal report is not offered: what everyone sees here is what everyone can open and mend, and its owner gives it to the institution first. Everyone who opens the page sees the pinned ones after those of the product, by name. The choice is of the institution, so it asks for the permission of the other choices of the institution, besides the Studio.
   - The pin holds the revision that was pinned. A later revision does not change the page; pinning the report again takes the page to its current revision.
   - The pin does not depend on who made the report. When anyone changes it, the page stays at the revision pinned; when the account of its author is disabled, the report stays on the page and still opens; when the report is deleted, its pin goes with it.
   - Everyone who opens the page sees the title of a pinned report and can open it and read its blocks. Pinning says so. Each person's own permissions and report branches still decide what the numbers count, so two people can read different numbers.
   - Removing one changes no report: it is still among those of the institution.
5. **What cannot be pinned**, with the reason: a report that asks something when it runs, because nobody is there to answer (a relative day, such as "the first day of this month", does it without asking); a report that reads personal data of a patron in any way, even in a filter; a statement in SQL; and a report that runs only in the form of before. It is checked where the report is offered, when it is pinned, in the writer, and again when the page is read, so a field that becomes personal later leaves the page.
6. **No patron data.** Only totals, of reports that read no personal field. The route is not one of those that show patrons, and the boundary test opens it with a patron on loan. For the same reason a run for this page writes no line in the History; opening a report from it does, as any run.
   An account that only runs reports sees the same numbers. It opens a pinned report at its own page, as it is now, and the page says so when the number is of an earlier revision. The numbers of the product are reports of nobody's library, which only the Studio opens, and the page names that permission.
7. **What an account does not see.** A number about something the account may not read is not on the page; a list at the end says which and the permission it needs. The numbers of loans, movements, holds, patrons, and accounts are of the account's [report branches](#report-branches), which the page names once.
8. **Cost.** The reports run one after the other in one of the two places for running reports. Once 5 seconds have passed no other starts: those left say so and can still be opened. A report that stops at its own deadline says why. When both places are taken, the page says so and keeps every button. A number that took a quarter of a second or more to count is shown again for five minutes without being counted, with the time it was counted and a link that counts it now. It is kept in memory only, for that account with the permissions and the report branches it has at the moment; a number that is quick to count is counted every time.
9. **History.** Pinning and removing are lines of the History of the report and of the staff account, with the number and the revision of the report.

## Report files

> Status: `RS1-06`.

The whole report as a file, from its result page, for an account that may export reports, which is checked again as the file is read. The file is named after the report.

1. **All of it.** Every line, not the page shown, in the order of the page and with the answers the report ran with. The file and its lines are read at one instant, checked like any run ("Report run"), and noted with its format before it is handed over.
2. **Formats.** CSV with a comma or a semicolon, with or without the mark by which Excel knows UTF-8 (it starts with the mark, and with the semicolon where the language writes a decimal comma, as Excel expects there); TSV; JSON; ODS; and XLSX.
3. **What a cell holds.** What the screen shows, with two differences for the program that reads it: a day is `YYYY-MM-DD`, with its time after a space and to the second when it has one (the screen stops at the minute), a month of its year is `YYYY-MM`, and a number is a number. In CSV and TSV an amount has the decimal mark of the interface's language; in the others it has a point. A text that a spreadsheet would run as a formula has an apostrophe before it in CSV and TSV, and is marked as text in ODS and XLSX. A number of more than 15 digits is text there, because Excel would round it. A control character, which their format cannot hold, becomes the sign U+FFFD.
4. **JSON** is one object: `version` 2, the `title`, the headings in `columns`, the lines in `rows`, their number in `total`, and in `totals` what each column comes to, when the report has totals. In the other formats that is one row more, the last, as on the screen.
5. **Memory.** Lines are written to a temporary file as they are read, and the file is sent from there, so the memory used does not grow with the report. A sort of many lines goes to a temporary file of the database for the same reason. The file is deleted when it was sent or given up.
6. **Limits.** 60 seconds to read and write it; 512 MB for CSV, TSV, and JSON, and 3 GB before compression for the others. A spreadsheet has 1,048,576 rows, headings included, and 32,767 characters in an XLSX or ODS cell. Over a limit there is no file, never part of one, and the page says which limit and what to choose instead.

## Ready reports

> Status: `RS2-06`, `RS4-06`, `RS7-04`, `RS5-04`, and `RS7-06`.

Reports the product brings written, on the page of templates (`/equipe/relatorios/estudio/modelos`), by what they are about. They are definitions of version 2, like one an operator writes, with no code of any library: what a library names is asked when the report runs. Each is offered to the accounts that may see what it shows.

1. **Collection by class and content.** The fixed report of items 5 to 7, rebuilt: the Items not withdrawn, main classes down the side and kinds of content along the top, with totals. It has the same counts. What differs is the shape: a cell with no Item is 0, where the fixed report has no line, and what has no class or no content comes first, as in every report of the Studio. The fixed report stays on its page, because an account without the Studio opens it there.
2. **Titles by author.** Each heading of an Agent with how many Works name it in any role, in the order of the headings. A Work that names it twice counts once (corpus `C-16`).
3. **Publishers with the most titles.** The 50 publishers with the most Instances, the largest count first. An Instance with no publisher does not count (corpus `C-24`).
4. **Checkouts, returns, renewals, and in-house uses by branch.** The fixed report of [circulation](#circulation), rebuilt: branches and patron categories down the side and each kind of movement along the top, for the days asked, with totals. It has the same counts for the account's report branches, and the renewals besides. A movement of nobody's category, as every in-house use, is in the line with no category. It is offered to whoever operates the desk.
5. **Registered and active patrons by category.** The fixed report of patrons, rebuilt: each category with its patrons in the branches picked, and how many of them borrowed since the day asked, with totals. It has the same counts for the account's report branches, and a category without patrons shows zero. It is offered to whoever sees patrons. Both fixed reports stay on their page, for accounts without the Studio.
6. **Every accepted entry of the [acceptance corpus](report-acceptance-corpus.md).** Besides `C-16` and `C-24` above:

   | About | Ready reports, with their entry |
   |---|---|
   | Catalog | Works in a range of numbers (`C-02`), publications between two years (`C-23`) |
   | Items | every Item, newest first (`C-01`), and in full (`C-17`), between two call numbers (`C-21`), with no barcode (`C-13`), not seen since a day (`C-14`), withdrawn (`C-07`) |
   | Loans | checkouts of each day from Monday to Friday (`C-19`), titles by returned loans (`C-08`), the 20 and the 50 titles most on loan (`C-20`, `C-26`) |
   | Loans, with the patron | open loans, with and without an additional field of the patron picked when it runs (`C-03`), overdue (`C-05`), due today (`C-25`), made today, all or of one material (`C-27`, `C-28`), returned (`C-09`), open and returned (`C-11`), the 200 latest renewals (`C-10`) |
   | Patrons | by day of enrolment (`C-04`), the 10 with the most returned loans (`C-12`), the 50 who owe the most (`C-22`), the holds they placed themselves (`C-06`) |

   `C-18` has no counterpart, because the core keeps no MARC record. `C-15` is the count of item 9.
7. **Lost Items and what replacing them costs.** Each lost Item by owning branch, with when it was lost, the status the library names, its barcode, title, and replacement cost, the latest first, and the total of the costs. It is of the whole collection, as every report of the catalog.
8. **Desk exceptions by reason.** Branches and reasons down the side, checkouts and renewals along the top, for the days asked, with totals ([below](#desk-exceptions-and-opac-sign-ins-in-a-report)). It is offered to whoever operates the desk.
9. **Sign-ins to the OPAC by category.** How many times patrons signed in, by home branch and patron category, for the days asked, with the total. It is offered to whoever operates the desk.
10. **Numbers an agency asks for.** The reports of each official form are a group of their own, with what to answer in which field: [reports a Brazilian library delivers](official-reports.md). Today it is the library part of the Census of Higher Education.
11. **Opening one** saves a copy under its title in the operator's library and opens it where it runs. The copy is the operator's: it can be shared and downloaded, and a later version of the product does not change it. When the library already has a report with that title, or is full, nothing is saved and the page says so.

## Report in the editor

> Status: `RS1-08`, and `RS3-05` for what left with the form editor.

Blocks over the catalog run on the whole collection, beside the blocks as from the page of a saved report. Nothing of them reads a sample any more.

1. **Run report** shows the lines beside the blocks as "Mistakes, result, and unsaved work", item 3, says. A saved report runs on its own page, with every page of lines, the order by a heading, and the file.
2. **The whole report as a file**, for an account that may export, is under the lines in the five formats of "Report files". There is one export: what was on the screen as "sample", "all matches", and "full collection summary" is now the same report.
3. **Summaries** count, add up, and compare every row the filter lets in. A total is never of a part of the collection, and there is no limit of groups other than the pages.
4. **What a value looks like.** As in "Report result", 12: names, not codes. A summary by owning or holding branch shows the number of the branch, as the author chose, and its name beside it, also in the file.
5. **Limits and refusals** are those of a run: 5 seconds for a page, 60 for a file, two jobs at a time, and the reason on the page with the draft untouched.
6. **What stays on a sample.** A report written in SQL over a source of version 1, whose first 1,000 rows are copied apart ([ADR 0009](../../adr/0009-report-studio.md)); the page says so, and its files are of that preview.

## Relations for SQL

> Status: `RS7-02`. Basis: [ADR 0035](../../adr/0035-sql-mode-over-the-report-model.md) and [the cost of publishing the relations](../../performance/report-publish-cost.md).

A statement an operator writes in SQL reads the entities of the report model, whole and joined, and never the library's database. It runs over a copy made for that run.

1. **The relations.** Each entity of the [report model](#report-model) is a relation with its name (`item`, `loan`), and its fields are columns with theirs. Each relation of the entity to one row is a column too, with the key of that row: `item.instance` joins `instance.id`. An entry of a list has the row it belongs to and its `position`: `contribution.work` and `contribution.position`. A movement has no key, and two can be equal in every column. A relation or a column of the model is published the day it is added.
2. **What a column holds.** What a cell of a block report holds ("Report query", item 5), so a text that is empty is NULL, a day is `YYYY-MM-DD`, a day with its time is `YYYY-MM-DDTHH:MM:SS` on the library's clock, a yes is 1 and a no is 0, an amount is in cents, a price of Acquisitions is in millionths, as it is kept, so that its sums are exact, and a coded value is the name the library gave it, or its number when it has none. One thing differs: a value of a list the product fixes is its term, the same in every language, instead of a number: the BIBFRAME class or property when there is one (`Person`, `Isbn`, `translationOf`), and the name the search index uses for the content and the carrier (`notated-music`, `disc`). Where a hold stands is `queued`, `suspended`, `in-transit`, `waiting`, `filled`, or `cancelled`, and how it came is `staff`, `patron`, `routing-list`, `imported`, or `suggestion`. What an account line is has a term too: `overdue`, `lost-item`, `rental`, or `hold` for a charge, `payment`, `write-off`, or `forgiven` for a credit, and the others in the same way. So have why a transfer was made (`to-home`, `for-hold`), the kind of a notice (`overdue-1`, `hold-ready`), its channel (`email`, `mobile`, `print`), and where it stands (`to-send`, `sent`, `failed`). The state of an issue is `expected`, `arrived`, `late`, or another of its states; that of an order line is `new`, `ordered`, `partial`, `complete`, or `cancelled`; and that of a suggestion is `pending`, `checked`, `accepted`, `rejected`, `ordered`, or `available`. A movement is `checkout`, `return`, `renewal`, or `in-house-use`, and a renewal came by `staff`, `patron`, `self-check`, `automatic`, or `imported`.
3. **Whose rows.** Those a block report would show to the account ("Report query", items 11 and 12). A row that points to one out of reach has NULL there. An entity that asks for a permission the account lacks is not published, and naming it is refused with the permission.
4. **Patrons.** `patron` has the patrons of the granted branches and, only when the statement reads the column of a loan that leads to a patron, those patrons too, whatever their home branch. Without the permission that sees patrons, `patron` has no personal column: naming one is refused with the name of the field and the permission. An anonymized patron has NULL in every one of them.
5. **What is read.** The statement is prepared first over empty relations, and SQLite says which columns it uses, in the answer or in a condition. Only those are copied, with the key of each relation, in one read of the database at one instant. The connection to the library is closed before the statement runs.
6. **What may be written.** One `SELECT`, with joins, subqueries, `WITH`, `UNION`, groups, and names the author gives. No recursion, no parameter other than `:today` and [its questions](#questions-in-sql), no other table, and no text in double quotes, which SQL keeps for names. Functions: `count`, `sum`, `total`, `avg`, `min`, `max`, `group_concat`; `coalesce`, `ifnull`, `nullif`, `iif`, `abs`, `round`; `length`, `lower`, `upper`, `trim`, `ltrim`, `rtrim`, `substr`, `instr`, `replace`, `like`; `date`, `strftime`, `julianday`; and three rules of Elzevir: `folded` (as a search compares), `filed` (as the catalog sorts), and `shelf` (as call numbers stand).
   - `lower` and `upper` know accents, unlike those of SQLite.
   - The day is `:today`, the day of the library. `'now'` and a date function with no day are refused, because they answer with the day of another time zone.
7. **The answer** is every line, in the order of the statement, in pages and in files like any report ("Report result", items 1 and 3; "Report files"), with the number of lines. The headings are the names the statement gives its columns. A day, an amount, or a yes is shown as the statement returns it: what comes out of an expression has no type of the model any more.
8. **Limits.** 4 KiB of text, 32 columns, expressions 24 deep, and 2,000 instructions of the compiled statement; 5 seconds for a page and 60 for a file, for the copy and the statement together; 512 MB of copy; a text of 256 KiB, and 4 MB of them in a page. Two report jobs run at a time, as for every kind of job.
9. **Refusals.** They say what and what to do, and the text stays as it was: a relation or a column that does not exist, by name; a function that is not one of these; a syntax error, near what; a permission, with the field or the relation; too long, naming the relations that were still being copied; too large. Where SQLite knows it, the place in the text is given. No refusal answers with part of a relation.
10. **History.** A run that reads a personal column writes the same line as a block report with one ("Patrons in a report"), before anything is shown. It names every personal column read, also one used only in a condition.
11. **Reports written before** over a source of version 1 (`inventory_v1` and the others) run as before, on its first 1,000 rows, and say so. A statement that names one of them is of that kind, and cannot also read a relation.
12. **The page.** **New query in SQL** on the page of the Studio opens `/equipe/relatorios/estudio/sql`, for an account with the permission of SQL. It starts with a query that joins two relations and runs as it is. The page has the box of the query, its name, **Run report**, and **Save privately**, needs no script, and lists at its end every relation and column the account can read, with what each is and which relation a column leads to.
   - The answer shows under the query, with its pages and files, saved or not. The way to another page takes the text that ran along with it.
   - A refusal comes first, with the focus. Where the place is known, a link puts the caret there. The text, the name, and the revision stay.
   - Saving works as in the page of the blocks: a query that cannot run is not saved, and a revision that came in between can be seen in another tab or saved over. With a script, leaving with a query that is not in the library asks first, also after it ran.
   - A query over a source of version 1 goes to the form it had.
13. **From the library** a report in SQL opens where every report runs, `/equipe/relatorios/estudio/{id}/rodar`, with **Change the query**, which opens `/equipe/relatorios/estudio/{id}/sql`. One shared by a colleague runs at the address it was received, for an account with the permission of SQL, over what that account may see.

## Questions in SQL

> Status: `RS7-03`. Basis: "Report questions", whose answers these are, and [ADR 0035](../../adr/0035-sql-mode-over-the-report-model.md).

A report in SQL asks whoever runs it, with the same fields, the same refusals, and the same limits as a report of blocks.

1. **What it asks.** A text, a whole number, a date, an amount, or a choice from a list of the library: at most 16 questions, each with a short name and, if the author gives them, the words the person reads. A question takes one answer or several. Several typed ones are pasted, one on each line, up to 10,000; several from a list are ticked. Every question needs an answer.
2. **How the query reads an answer.**
   - One is the parameter `:name`: `WHERE home_branch = :branch`.
   - Several are a relation with the name of the question and one column, `value`, with a row for each answer: `WHERE barcode IN codes`. It joins like any other, so the pasted codes the library does not have are a `LEFT JOIN` away.
   - An answer is given to the database as a value, never as part of the text. A quote, a comment, or a second statement in an answer is only a text that matches nothing.
3. **What the value is.** A date is `YYYY-MM-DD` and an amount is in cents, as in the columns. A choice is what the column holds: the name for a list of names, and the number of the branch, which is what every column that leads to a branch has. Two values of one name are picked together.
4. **The lists** are those of the columns of the report model that have one, named by the column (`item.policy`, `branch.id`), so a new list of the model is offered the day it is added. An account is offered those of the columns it can read. The values are those of the moment the report runs.
5. **Names.** Lower-case letters without accents, digits, and `_`, starting with a letter, up to 40. `today` is taken; the name of a relation is taken for a question of several answers. A word SQL keeps for itself, such as `order`, goes between double quotes when it is a relation.
6. **The query and the questions agree.** A parameter that is not a question, and a question the query does not use, are refused with what to write. Running a query with `:codes` that no question has adds the question to the page, as a text, for the author to say what it takes.
7. **The page that writes the query** has the questions under it, one row for each and an empty one, without a script. **Run report** asks them there before it runs. The answers stay on the page and are not saved with the report.
8. **Where it runs.** `/equipe/relatorios/estudio/{id}/rodar` and the address of a shared report ask as for any report. The way to another page of the lines and the file take the answers along.
9. **What is kept.** A query with no question is kept as its text, as before. One with questions is kept as an object with `statement` and `questions`, under the same 8,192 characters of any definition; the definition file has that object in place of the text. The History of the report shows each question; the History of a run has no answer.
10. **A source of version 1** takes no question: its form keeps the one value it had.

## Loans in a report

> Status: `RS4-01` and `RS4-03`. Basis: [ADR 0027](../../adr/0027-compiled-report-queries.md), decision 2. The patron of a loan is in "Patrons in a report".

1. **One row for each loan**, open or returned. The desk keeps the open ones in a table and moves each to another when it comes back; a report reads the two one after the other, so a loan is there once before and after. A loan declared lost and closed is a returned one, as in the History of the Item.
2. **Fields.**

   | Field | What it holds |
   |---|---|
   | Loan number | the number it had while open; a loan brought closed from another system, or returned before Elzevir kept that number, has none, and shows the number of its record with a minus sign |
   | Still on loan | yes while it is open |
   | Checked out on, due on, returned on, last renewed on | the day, and apart the day with its time; there is no return while it is open |
   | Overdue | yes when it is still out and its due day is before the day of the report |
   | Days overdue | how many days of the calendar after the due day it is today, or came back; zero when it is or was on time |
   | Hour of the checkout, hour of the return | a number from 0 to 23, to find the busy hours |
   | Renewals | how many times |
   | Renewed automatically | whether the loan asks for it; the desk does not keep this after the return, so a returned loan has no value |
   | For use on site | yes or no |
   | Patron category | of a returned loan, the category when it came back; of an open one, the category the patron has today |

   It leads to its Item, and through it to the record; to the branch that lent it; and to the branch that received it. An Item that was deleted leaves its loans, with nothing under the Item's fields.
3. **The clock is the library's.** A day and an hour are those written at the desk, with the offset of that moment, so a report never moves a loan to another day when the clock changes or the time zone is corrected later. The [circulation totals](#circulation) and the [daily returns](#daily-returns) read days the same way.
4. **Who reads them.** Whoever operates the desk, and only the loans that one of the account's [report branches](#report-branches) lent or received: the rules of the lists of [open loans](#individual-open-loans) and of [daily returns](#daily-returns), together. The page names those branches ("Report result", item 6).
5. **On an Item.** "On loan" and "times lent" are facts of the Item: every branch counts and no permission of the desk is asked, as the catalog already shows whether an Item is out. The list of an Item's loans, which a filter can look into ("lent since March", "never lent"), has only the loans of item 4 and asks for the desk. So "never lent" by the list means never by these branches, and "times lent" equal to zero means never.
6. **Overdue.** A loan due today is not overdue, as in the list of [open loans](#individual-open-loans). The days count closed days too, and do not say what is owed: the rules of the fine have their own days and grace. The time a loan is due, and a change of the clock, change nothing. To collect, a report brings in the same line the patron with every way to reach them, the title, the barcode, the shelf, and the days, the longest first (entry C-05 of the [corpus](report-acceptance-corpus.md), which a test runs). The replacement price is a field of the Item.
7. **The count agrees.** Tests compare the loans of a period with the two tables counted by hand, before and after a return.
8. **Cost.** Each table is read once, and a test of the loans of an Item uses the index each table has by Item, without going through the whole history. A report of what is overdue does not read the returned loans. Each table also has an index by the day of issue, so a report of a period reads the loans of that period and no others. A test reads the plan of each.

## Circulation movements in a report

> Status: `RS4-06`. Basis: [renewal](../circulation/renewal.md), item 6c; [ADR 0027](../../adr/0027-compiled-report-queries.md), decision 2.

1. **One row for each thing the desk did**: a checkout, a return, a renewal, or an in-house use. A loan that came back is two movements, one on the day it was lent and one on the day it returned, each at the branch where it happened. A renewal the patron makes is at the branch the network counts it for, or at none ([which branch supplies the rule](../circulation/branch-rules.md), item 10); one at none is read with those of the branch that lent the Item. So one report can put checkouts and returns side by side by day, hour, or branch, which the loans alone cannot, since a loan has one row.
2. **Fields.**

   | Field | What it holds |
   |---|---|
   | Movement | checkout, return, renewal, or in-house use |
   | Happened on | the day, and apart the day with its time |
   | Hour it happened | a number from 0 to 23 |
   | Patron category | of a checkout, a return, and a renewal, the category of the loan ("Loans in a report", item 2); an in-house use has none |
   | For use on site | of a checkout and a return |
   | Renewed by | of a renewal: the staff, the patron on the OPAC or by the API, the patron at a self-check machine, the automatic run, or another system it was brought from; empty when nothing recorded it |

   It leads to its Item, to its patron, and to the branch where it happened.
3. **Who reads them.** Whoever operates the desk, and only the movements at the account's [report branches](#report-branches). The patron is read with the movement, as the patron of a loan, and asks for the same permission.
4. **The count agrees.** A test compares each kind with its tables counted by hand, and the checkouts, returns, and in-house uses with the [circulation totals](#circulation).
5. **Cost.** Each table is found by the day of what happened, so a period reads the movements of that period.

## Patrons in a report

> Status: `RS4-02`. Basis: [ADR 0027](../../adr/0027-compiled-report-queries.md), decision 3 and "Decisions on the open questions" (Paulo, 2026-12-21: patron fields in reports, behind the permission and in the History); [LGPD](../circulation/lgpd.md), items 31 to 33a.

1. **One row for each record**, anonymized ones too, because they still count in what the library did. "Anonymized" tells them apart, so a list to write to leaves them out with one test.
2. **Fields.** Personal: name (as every list writes it, "Surname, Name", with the preferred name when the patron has one, and the first name when not), surname, first name, preferred name, card number, external identifier, date of birth, e-mail, second e-mail, phone, mobile number, address. Not personal: number of the record, category, the days of enrolment, of its end, and of the last checkout, how many Items are on loan now, whether the patron keeps a reading history, anonymized. It leads to the home branch, and a filter can look into the patron's loans.
   - Three fields of the record are not offered, on purpose. The ID number is shown one at a time in the record, and each time is noted. The staff note is free words about a person. The password is a secret.
   - "Last checkout on" stays when the loan itself loses its patron, as in the fixed report of active patrons.
3. **Who reads them.** Whoever sees patrons (`see_patrons`), and of the patrons, those whose home branch is one of the account's [report branches](#report-branches). To work at the desk is not enough: opening one record to lend is one thing, and a list of everyone's phones is another. A report that uses a patron in any way (a column, a filter, the order, a group, a measure, a list) is refused without the permission, on the page, in the file, and at the address of a shared report, with the name of the field and of the permission.
4. **The patron of a loan** is read with the loan, whatever the patron's home branch: the desk that lent the Item has to be able to ask for it back. A returned loan has a patron only when that patron kept a reading history at the return and has not asked to forget it, because the others are taken off the loan when it comes back.
5. **Anonymized.** No personal field of the record has a value, in a column, a filter, or a group. It does not depend on the columns being empty: a text left there would neither be shown nor found.
6. **History.** Each page and each file with a personal field writes one line in the History of the staff account, before it leaves the server: which report, which personal fields, and whether it was a file. The line has no patron, no answer, and nothing that was read. If it cannot be written, nothing is shown. It is not an opening of each record, so it is not in each patron's History nor in the count the patron sees on the Privacy page.
7. **Out of the browser.** The page of a report says `no-store` and has the mark of the pages that may show a patron.
8. **Additional fields.** The fields the library adds to its patrons ([patron attributes](../circulation/patron-attributes.md)) are the library's own, so the model does not name them. Each value is a row of `patron_field_value`, with its field, chosen by name from the library's list, and what it says: the text, the day as `YYYY-MM-DD`, or the name of the option.
   - A column shows one of them for each patron, or for the patron of each loan or hold: the values of the list "Additional fields" whose field is that one, joined ("Report definition", item 3). A field that repeats shows each of its values once.
   - A value is personal, whatever the field is: the library decides what it asks for. It follows items 3 to 6. Its rows are deleted when the patron is anonymized.

## Holds in a report

> Status: `RS4-04`. Basis: [holds](../circulation/holds.md); [ADR 0027](../../adr/0027-compiled-report-queries.md), decision 2.

1. **One row for each hold**, active or ended. The desk keeps the active ones in one table and moves each to another when it is filled or cancelled; a report reads the two one after the other. An ended hold has another number, with a minus sign, because the history does not keep the one it had.
2. **Fields.**

   | Field | What it holds |
   |---|---|
   | Hold number | see item 1 |
   | Active | yes until it is filled or cancelled |
   | State of the hold | in the queue, suspended, in transit to the pickup branch, waiting for pickup; and, once ended, filled or cancelled |
   | Placed by | the channel: the staff, the patron (on the OPAC or by the API), a routing list, a purchase suggestion, or another system it was brought from. It is recorded with the hold ([holds](../circulation/holds.md), item 7); one that ended before it was recorded has none |
   | Placed on, ended on | the day; the end also with its time |
   | Place in the queue | of an active hold not yet set aside |
   | For one Item | whether the patron asked for that Item and no other |
   | Suspended until, waiting since, pickup by | the days the desk works with |
   | Patron asked to cancel | whether a request waits for the staff |
   | Reason for cancellation | the name it had then |

   The fields of the queue and of the pickup are of active holds: the history does not keep them, and an ended hold has no value there. A hold leads to its Instance, to the Item it is for or was given, to the patron, and to the pickup branch. An Instance or an Item that was deleted leaves its ended holds, with nothing under its fields.
3. **Who reads them.** Whoever works on holds (`holds`), and only those to be picked up at one of the account's [report branches](#report-branches). The place in the queue is the one in the whole queue, whatever the branches of the others in it.
4. **The patron of a hold** is read with it, whatever the patron's home branch, as the patron of a loan, and asks for the same permission. An ended hold has a patron only when that patron kept a reading history when it ended and has not asked to forget it.
5. **Who placed it.** A report of what patrons ask for by themselves is one test on the channel (entry C-06 of the [corpus](report-acceptance-corpus.md), which a test runs). Koha has no such field, and its report guesses it from the action log.
6. **The count agrees.** A test compares the active and the ended holds with the two tables counted by hand.

## Accounts in a report

> Status: `RS4-05`. Basis: [patron account](../circulation/account.md); [ADR 0027](../../adr/0027-compiled-report-queries.md), decision 2.

1. **One row for each line** of a patron's account: a debit, which the patron owes, or a credit, which was paid or given. A void credit and the debit that voids it are both there, as in the account.
2. **Fields.**

   | Field | What it holds |
   |---|---|
   | Line number | the number of the line in the account |
   | Is a debit | no for a credit |
   | Type of account line | the types of the account ([account](../circulation/account.md), items 27 and 34), by the name the patron record gives each; a type this version does not know has none |
   | Voided | yes for a credit that was voided |
   | Amount | what the line was made for: more than zero for a debit, less than zero for a credit |
   | Outstanding | what is left of it: to pay, or, below zero, of a credit not yet used |
   | Owed | what is left to pay of a debit, and zero for a credit |
   | Posted on, last changed on | the days; the first also with its time |
   | Payment method | the method of a payment, by the name it had when it was received ([account](../circulation/account.md), items 50 to 53); a line without one has none |

   It leads to the patron, to the Item it is about, and to the branch that made it.
3. **Money is cents** from the table to the last step, where the screen writes it in the way of the language and a file in digits. A sum of amounts is exact.
4. **What a patron owes** is the sum of "Owed", the rule of the desk: credit not yet used does not make a debt smaller ([account](../circulation/account.md), item 8). A test compares it with the lines counted by hand, and runs entry C-22 of the [corpus](report-acceptance-corpus.md), the 50 patrons who owe the most.
5. **Who reads them.** Whoever operates the desk, as on the patron record, and only the lines that one of the account's [report branches](#report-branches) made, or of a patron registered at one of them. So the home branch of a patron has the whole account, with the lines that name no branch, and another branch has only what it made. The name of the patron asks for the permission that sees patrons; a total does not.
6. **Not here.** The note of a line is free words of the staff, and who posted it is told by the History. The movements between a payment and the debits it paid are not rows of a report yet.

## Transfers and notices in a report

> Status: `RS4-09`. Basis: [transfers](../circulation/transfers.md); [notices](../circulation/notices.md); [ADR 0027](../../adr/0027-compiled-report-queries.md), decision 2.

1. **Transfer: one row for each travel of an Item**, from the day it was sent. One the staff cancelled, or replaced with another, is not kept, so it is in no report ([transfers](../circulation/transfers.md), items 5 and 8).

   | Field | What it holds |
   |---|---|
   | Transfer number | the number of the row |
   | In transit | yes until it arrives |
   | Why | the reasons of the transfers page; one brought from another system that this version does not name has none |
   | Sent on, arrived on | the days; each also with its time |

   It leads to the Item, which can have left the catalog since, to the branch it left, and to the branch it goes to. What is late is a test on the day it was sent: before three days ago is what the transfers page marks.
2. **Notice: one row for each notice written to a patron**, whatever became of it, as in the [notice center](../circulation/notices.md), item 42. A claim or an order to a vendor is not a notice of a patron and is not here.

   | Field | What it holds |
   |---|---|
   | Notice number | the number of the notice |
   | Type of notice | the names of the notices page, each level of the overdue notice apart; one this version has no name for has none |
   | Channel | e-mail, phone, or paper |
   | State of the notice | to send, to print, sent, or failed |
   | Written on | the day it was queued |
   | Sent on | the day it went out, also with its time; none for one that failed |

   It leads to the patron and to the branch that wrote it. An anonymized patron's notices count, and show no patron.
3. **The totals are those of the tables.** A test compares the transfers in transit by branch and the notices sent by channel with the tables, counted by hand.
4. **Who reads them.** Transfers ask for the back office of circulation, as their page does, and belong to both branches. Notices ask for the circulation desk, as the notice center does, and belong to the branch that wrote them. Whom a notice was written to asks for the permission that sees patrons as well.
5. **Not here.** The address or number one notice went to, which is personal and can be old: the patron leads to those of today. What a notice was about is not a list of a report yet.

## Serials in a report

> Status: `RS4-08`. Basis: [subscriptions](../serials/subscriptions.md); [receiving](../serials/receiving.md); [ADR 0027](../../adr/0027-compiled-report-queries.md), decision 2.

1. **Subscription: one row for each**, closed or not.

   | Field | What it holds |
   |---|---|
   | Subscription number | the number of the record |
   | Closed | whether it was closed |
   | Starts on, ends on, last renewed on | the days; a subscription with no last day has none |
   | Days of grace | how long after its day an issue is not late yet |
   | Makes items on arrival | whether receiving an issue makes an Item |
   | Call number, location, collection | what its Items take |
   | Note, staff note | the two notes of its record |
   | Number of issues | how many it has, in every state |

   It leads to the Instance, to its branch, and to its vendor when it has one, and has the list of its issues. An Instance has the list of its subscriptions.
2. **Serial issue: one row for each issue** of a subscription, the expected one with the others.

   | Field | What it holds |
   |---|---|
   | Record number of the issue | the number of the row |
   | State of the issue | the fourteen states of [receiving](../serials/receiving.md), item 2, by the names of its form |
   | Planned for, published on | the days, when it has them |
   | Date as printed | the words of the staff |
   | Number written by staff | the number, when staff typed one |
   | Times claimed, last claimed on | the claims sent to the vendor |
   | Note about the issue | the note of its form |

   It leads to its subscription.
3. **The totals are those of the Serials screens.** A test counts the issues of each subscription by state, as its list of issues reads them, and compares each count: expected, arrived, late, and the others.
4. **Who reads them.** Whoever receives issues, and only the subscriptions of the account's [report branches](#report-branches). An issue belongs to the branch of its subscription.
5. **Not here.** The number that a numbering pattern writes for an issue, and the name of a frequency or a pattern of the product: each is written in the language of the screen, with the names of months and seasons, by code the database does not run. The dates of an issue say which it is.

## Acquisitions in a report

> Status: `RS4-07`. Basis: [budgets](../acquisitions/budgets.md); [orders](../acquisitions/orders.md); [receiving](../acquisitions/receiving.md); [vendors](../acquisitions/vendors.md); [suggestions](../acquisitions/suggestions.md); [ADR 0027](../../adr/0027-compiled-report-queries.md), decision 2.

1. **The rows.** Each is what its page in Acquisitions shows as one record.

   | Entity | What it offers | Leads to | Lists |
   |---|---|---|---|
   | Vendor | number, name, whether it is active, the notes for staff | | baskets, invoices |
   | Budget | number, description, first and last day, total, whether it is active and locked | | funds |
   | Fund | number, code, name, amount given, ordered, spent, available, the amount that gives a warning, notes | budget, the fund above, branch | funds below, order lines |
   | Basket | number, name, created on, whether and when it was closed, whether it is standing, its group and contract, its two notes | vendor; branches of billing, delivery, and management | order lines |
   | Order line | number, status, copies ordered and received, what it charges its fund as ordered and as spent, list price and its currency, the cost of one copy as estimated and as paid, each with the tax and without it, the cost of the whole line with the tax and without it, as the basket's page adds it, tax, replacement price, whether the price is uncertain; created, expected, received, and cancelled on, and why; claims and the last one; its two notes | basket, Instance, fund, invoice, the subscription it pays for | |
   | Invoice | record number, number, shipped and billed on, whether and when it was closed, shipping cost, sum of its adjustments, how many lines were received on it | vendor, the fund of the shipping cost | |
   | Purchase suggestion | number, status, title, author, publisher, place, series, ISBN, year, copies, format, the two reasons, staff note, expected cost, suggested, looked at, accepted, and declined on, whether it is archived | patron, branch, Instance, order line | |

   An Instance has the lists of its order lines and of its suggestions.
2. **Ordered, spent, and available are those of the budget page** ([budgets](../acquisitions/budgets.md), items 17 to 19): the lines of the fund, the shipping costs, and the adjustments, with or without the tax and rounded or not, as the library chose in `[acquisitions]`. They are of the fund alone, without the funds below it, as in the first column of that page. The sum of its lines is less than the fund when an invoice charged it something else. A test compares a report with the budget page in the four ways a library can choose, with prices of a fraction of a cent, a line received in part, and one cancelled after it was received.
3. **An amount here keeps its fractions of a cent.** Acquisitions keep amounts in millionths. A sum adds them as they are, and the total is rounded once, when it is shown. A test of an amount compares it to the cent, as it is shown: a price shown as 1.23 is equal to 1.23.
4. **Who reads them.** Whoever opens the page of each:

   | Rows | Permission, one of |
   |---|---|
   | Budgets and funds | budgets, funds, every fund |
   | Baskets and order lines | orders, every order |
   | Invoices | any permission of Acquisitions, as on their page |
   | Purchase suggestions | purchase suggestions |
   | Vendors | none of their own: the name is on every order, invoice, and subscription. The notes need the permission to keep vendors |

   - Of the funds, only those the account may use, by the rule of the budget page ([budgets](../acquisitions/budgets.md), item 12). A line of another fund is there, as on the pages of orders, and its fund is empty.
   - The patron who made a suggestion is a patron ("Patrons in a report"), with the permission, the declaration, and the note in the History of any other.
5. **The report of funds of version 1.** A saved report of source 103 opens as a report of the funds, in the order of their codes. The budget, which was chosen beside the report, becomes its first question. The beginning of the code, which was also typed beside it, is not kept: it is a filter anyone can add to the report. Amounts are compared to the cent, where version 1 compared the millionths that nobody saw.
6. **Not here.** The contacts of a vendor, which are people, and its addresses. What a patron wrote in a suggestion, personal data that a purchase does not need. Who created or decided something, which the History tells. The discount and the tax rate, whose effect is in the prices.

## Desk exceptions and OPAC sign-ins in a report

> Status: `RS5-04`. Entities `desk_exception` and `opac_sign_ins` of the report model; migration 291.

What the fixed reports and the wizards of Koha leave to SQL: which rules the desk passes over, and whether the OPAC is being used.

1. **A desk exception is one row:** the operation it was used in (a checkout or a renewal), when, the reason the library picked, the branch of the desk, the Item, and the staff account that opened it, which is the one that operated, also when another authorized it on the spot ([desk exceptions](../circulation/desk-exceptions.md), item 39): who authorized is in the History. One exception covers every situation of its operation ([desk exceptions](../circulation/desk-exceptions.md), item 13), so it counts once.
2. **It never says for whom.** The patron and the note the desk wrote are not in the table: the note is free text about a person. Both stay in the History, for whoever may read it there.
3. **An exception with no reason** is one written while the register was empty. It shows with no value, and "missing" finds it.
4. **The account that opened it** is offered to an account with the "staff accounts" permission, as each colleague's work is not for everyone at the desk. A question about it shows no names to the others, and the report is refused when it runs, saying which permission it asks for.
5. **Where it comes from.** The checkout and the renewal write the row in the same transaction as the operation. Migration 291 fills in those from before from the audit log, whose entry keeps the exception whole. A renewal logged before the desk was recorded takes the branch of its own row. An exception whose branch cannot be known is left out, and stays in the log. The exception of a checkout undone by mistake goes with it ([checkout](../circulation/checkout.md), item 38), and only the log keeps both.
6. **Sign-ins to the OPAC are a count** (corpus `C-15`, Paulo, 2026-12-23): how many times patrons of a branch and of a category signed in on a day. No table says who, so no report can ([LGPD](../circulation/lgpd.md), item 33b). It starts counting with the version that brings it, because nothing recorded sign-ins before.
7. **Who sees them.** Both need the permission to operate the desk and are limited to the account's report branches: the branch of the desk for an exception, the home branch of the patrons for a sign-in.
8. **Lost Items need no entity of their own.** They are Items with "lost" set: the Item has the status, the day, the owning branch, and the replacement cost, and a test compares the ready report with the table.

## Courses in a report

> Status: `W6-01`, the last pull request. Entities `course_period`, `course_item`, and `course_entry` of the report model; no migration. Koha has no report of its course reserves: a library writes one in SQL.

1. **A period is one row** ([course reserves](../circulation/course-reserves.md), item 12): the name, the number, and the department of its course, the term, the class, the instructors in one text, the first and the last day, whether it is switched on, the students, how many Items are aside, and how many titles its list has. A course in two periods is two rows, and a period with no last day has none.
2. **An Item set aside is one row for each period that has it:** what the course says (policy, location, collection), the day it was put back on its shelf, and the **loans during the period**. The Item leads to its own policy and place, so a report shows both side by side, and from the Items one asks which were set aside by some course, or by none.
3. **The loans during the period** are those of the Item made on a day from the first to the last, open or returned, by the clock of the library. A loan follows the rule of its own day (course reserves, item 7). Days on which the period was switched off by hand count too, since nothing keeps when it was.
4. **A title of a reading list is one row:** the title as the list has it, basic or complementary, its position, whether any edition serves, and two counts. *Items of the title* are those of the edition, or of every edition when any serves, but the lost and the withdrawn. *Set aside for the period* are those of them that this period has. They say how many there are, whatever their branch, and not how many may be lent: that, and the online access, is on the page to print of the period (course reserves, item 26g).
5. **Who sees them.** Whoever opens the pages of the courses, with any of the three permissions, and of every branch, as there. Nothing leads to a patron, and an instructor is a name (course reserves, item 13).
6. **With the module off**, the Studio does not offer the three entities, nor what leads to them, nor their ready reports; the page of SQL does not name them, and the assistant is told that the module is off. A report that already reads them goes on working, as for the field of an offline loan.
7. **Ready reports:** the Items set aside in the periods in force on a day, with their loans; the loans during the periods that began between two days, by course; and the titles of the reading lists in force on a day, with their Items and the students.
8. **Not here.** The notes of the period and of the titles, which are free text.

## Requests between libraries in a report

> Status: `W6-03`, part 13. Entities `interlibrary_request`, `interlibrary_ask`, and `partner_library` of the report model; no migration. Koha has no report of its interlibrary loans: a library writes one in SQL.

1. **A request is one row** ([interlibrary loan](../circulation/interlibrary-loan.md), item 16), asked by us or by a partner: its number, who asks, whether a book or a copy, the state, the name the library gave to where it is, the batch, what was described, the number the partner gave, the days (asked, of use until, supplied, wanted back, ended), the reason of a refusal or cancellation, whether it was made on the OPAC and over a limit, what the partner charges, and what the library paid.
2. **Supplied** is the day the book of the partner arrived, the day ours left, or the day a copy was delivered, and stays so when the request ends in another way later. *Days until it was supplied* are those from the day it was asked for. A request that was not supplied has neither.
3. **It leads to** the partner (the one that asks, or the last one asked), the branch, the patron, until they are forgotten, and **our Item** that was sent. From the Items one asks which went to partners. The Item of a partner is not named: it is in the catalog only to be lent, and no report of the collection counts it (interlibrary loan, item 33), while its loans are in the report of loans.
4. **Each time a partner was asked is one row**, since a request may be refused by one and supplied by the next: the days it was asked and it answered and how many between them, whether it accepted, the reason it gave, its number for the request, and whether it was asked by e-mail. One that has not answered has no answer.
5. **A partner is one row:** name, code, what it supplies, for how many days, whether it is in use, and how many times it was asked, by any branch.
6. **Who sees them.** Whoever sees or handles the requests, and of the partners also whoever keeps them. Requests and askings are those of the report branches of the account. The patron needs the permission to see patrons, as in every report, and the History says who read one.
7. **With the module off**, the Studio, its page of SQL, and the assistant offer none of this, as for the courses.
8. **Ready reports:** the requests made between two days, one by one; how many there were by who asked, kind, and state, with the mean time and the cost; and what each partner answered, with the mean time.
9. **Not here.** The notes, the message of the patron, the comments, the terms accepted, whom to talk to at a partner, and the volume, issue, and pages of a copy, which are on the page of the request. What the patron was charged is an account line, and is in the report of accounts.

## Copies of articles in a report

> Status: `W7-11`. Entity `article_copy` of the report model. Koha has no report of its article requests.

1. **A copy is one row** ([copies of articles](../circulation/article-copies.md)): its number, where it is, on paper or as a file, the journal or book, and what was described of the article (title, author, volume, issue, date, pages, chapters, only the table of contents); the days it was asked for and ended, how many between them when it was delivered, the reason of a refusal or cancellation, and whether it was asked for on the OPAC.
2. **It leads to** the Instance and the Item, while they are in the catalog, the branch where it is picked up, and the patron, until they are forgotten.
3. **Who sees them:** the permission `article_copies`, in the report branches of the account; the patron needs the permission to see patrons.
4. **With the module off**, none of this is offered. The reports of the requests between libraries never have a copy from our own shelves.
5. **Not here:** the notes, the message of the patron, the comments and the addresses of the files. What was charged is an account line.

## Reports of the institution

> Status: `RS6-01`. Basis: Koha's saved reports (`reports/guided_reports.pl`, `C4/Reports/Guided.pm`, tables `saved_sql` and `authorised_values` with `REPORT_GROUP` and `REPORT_SUBGROUP`). Migration 349.

In Koha every saved report belongs to everyone who opens reports. Until here every report of the Studio belonged to one person, and another could only take a copy. A library needs both.

1. **A report belongs to a person or to the institution.** A personal report is as before: only its owner opens and changes it, and shares copies. A report of the institution is listed to every account that opens the Studio, which runs it, copies it, and changes it, as `create_reports` allows in Koha. A run still asks the account for what the report reads: the branches granted to it, and the permission of each entity and field.
2. **Moving.** The owner moves a report to the institution, with a title no other report of the institution has. It leaves the owner's reports, with its revisions; its copies in the hands of others go, as after any new revision, because everyone opens the original now. Nobody owns it after that: an account that is disabled takes no report of the institution with it. The way back is a copy: any account can take one for itself, and deleting the original is item 5.
3. **Groups and subgroups.** The reports of the institution are listed by group and, inside it, by subgroup, two levels as in Koha. A report without a group is listed first. A group is a name the library writes, up to 60 characters, and no two of the same place are equal, letter case aside. A group is created when it is first used, and it can be renamed. Renaming one to a name that is there joins the two. One that no report uses is not in the filter of the list, and it stays offered until it is deleted. Deleting a group leaves its reports without one and deletes the subgroups inside it.
4. **SQL reports.** One written in SQL is of the institution as any other, and only accounts with the SQL permission see it in the list, open it, or change it, the rule of the personal library.
5. **Deleting.** Whoever changes a report of the institution can delete it, saying so in a second step. It stops existing for everyone, with its revisions. The History keeps that it existed, with its title.
6. **Two people at once.** A change says the revision it started from. When someone saved in between, nothing is saved, the page says who is ahead and when that was saved, and what was typed stays.
7. **History.** Every report has a History, read by the audit reader: created, each new revision, moved to the institution, put in a group, deleted. Each run is in the History of the account that ran it. The History of a report of the institution is for whoever opens it; that of a personal one is its owner's, and that of a deleted one is for every account with the Studio. It says who and when, and never the text of the report.
8. **What comes from Koha.** The switch brings the groups and the subgroups with their names (`REPORT_GROUP`, `REPORT_SUBGROUP`, whose `lib_opac` is the code of the group above), so the library finds its shelves ready. The codes are read at the boundary and not kept. The SQL of the reports does not come (corpus, item 11), and what stays behind is on the [switch list](../migration/koha-left-behind.md).
9. **Differences from Koha.** A report has an owner until it is given to everyone, so a draft does not crowd the list of the library. There are two levels with free names, without codes. Koha lets two people overwrite each other.
10. **Limits.** The institution keeps up to 1,000 reports. A report keeps up to 100 revisions, as a personal one does. A title has up to 100 characters.
11. **Screens.** All ask for the Studio permission, and none is in the hub of another area.

| Address | What it is |
|---|---|
| `/equipe/relatorios/instituicao` | The list: search by title, by group, and by one's favorites; sorted by group, title, or last revision; 50 to a page |
| `/equipe/relatorios/instituicao/{id}` | One report: who saved the current revision, its group, its deletion |
| `/equipe/relatorios/instituicao/grupos` | The groups: another name, joining, deletion |
| `/equipe/relatorios/estudio/{id}/instituicao` | Giving a report of one's own to the institution, reached from its revision history |
| `/equipe/relatorios/estudio/{id}/alteracoes` | The History of a report |

Running, editing, the revisions, and the copies are the pages of the Studio, the same for both kinds of report.

## Running apart from creating

> Status: `RS6-02`. Basis: Koha's `reports.execute_reports` and `reports.create_reports` (`reports/guided_reports.pl`, `installer/data/mysql/mandatory/userpermissions.sql`). No migration.

In Koha a member of the staff may run the saved reports without being able to write one. In the Studio both came with the same permission, so whoever needed one list also got the editor.

1. **The permission.** "Run the institution's reports" (`run_reports`) opens the list of the reports of the institution, their questions, and their results. It opens no editor, no revision, no copy, no personal report, and not the rows behind a number ("From a number to its rows"), which are a report of their own. The Studio runs reports as well, so an account with the Studio needs nothing more, and no account or profile loses anything.
2. **What is listed.** The reports that run without the editor. One written in SQL, and one of version 1 that only the editor opens, are left out of the list of an account that only runs, and answer with the refusal page at their address.
3. **What each account sees.** The run asks the account for the same as before: the branches granted to it, and the permission of each entity and field. A report with patrons asks for the permission to see patrons of whoever runs it, whoever wrote it, and the History notes who read which fields.
4. **Files** still ask for the permission to export (`report_export`), now with running or with the Studio.
5. **Favorites** are of each account, with the Studio or without.
6. **At the address of the editor**, and at every other address of the Studio, an account that only runs gets the refusal page, which names the permission it lacks.
7. **From Koha.** An account with `execute_reports` gets this permission and the one to export. Until here it got only the second, which opened nothing by itself.

## Kept results

> Status: `RS6-03`. Basis: Koha's stored results (`misc/cronjobs/runreport.pl --store-results`, `C4::Reports::Guided::store_results` and `format_results`, table `saved_reports`) and their deletion (`misc/cronjobs/cleanup_database.pl --reports`). Choice 1 of the [four approved by Paulo on 2026-12-23](../../architecture/03-reconstruction-strategy.md#report-studio-phases-r5-to-r8-adr-0027). Migration 359.

A statistic of last month cannot be read again next year: the loans went on, and the patrons were anonymized. Koha stores a result when a scheduled task asks for it, and deletes it only if the server was told to.

1. **Keeping.** The page of a result has **Keep this result**, when it has a line. The whole report runs again with the same answers and in the same order, and what it gives at that instant is kept: its columns, every line, the totals, and the branches it read. The page of the report lists what is kept, the newest first. A report given by somebody as a copy is kept after it is among one's own. A report in SQL keeps nothing: a statement does not tell which patrons its lines came from, so its result could not leave with them (point 6). It is taken as a file.
2. **Opening.** A kept result opens at its own address without a new run. It says when it was run, by whom, with which answers, and until when it is kept. It pages as a result does, and it leaves as a file with the permission to export. Its chart, when the report has one, is of the first lines that were kept. It does not sort: it is a record. One button runs the report again with these answers, and a link opens its questions.
3. **It does not change.** It keeps the columns and the names of the day it ran, when the report, a category, or an Item was changed since. Deleting the report deletes what was kept of it, and the page of deletion says how many results go.
4. **Who opens it.** Whoever may run the report: its owner, or for a report of the institution every account that runs reports. The account is asked on every opening for what the run would ask: the permission of each entity and field it reads, in a column or in a test, and every branch and fund the result was read with. An account with fewer branches than whoever kept it does not see it cut, because a total has no parts to take away: it is refused, by name, and can run the report for itself. The list says of such a result that it reads what the account may not see, and not how many lines it has: a count of the loans of another branch is something of that branch.
5. **Validity.** Two choices of the library, in the group "Privacy" ([policy choices](policy-choices.md), item 60), each a closed list: for a result that reads a personal field of a patron, 7, 15, **30** (to start with), 60, 90, 180, or 365 days, and never without limit; for the others, **without limit** (to start with), 30, 90, or 365 days, or 2 or 5 years. A result past its validity does not open from that day on and is deleted by the daily run. The validity counts from the day it ran and follows the choice of today: a shorter one also ends the older results, and the preview of the choice counts how many.
6. **Anonymization.** A result that shows a patron, or was found by something personal of theirs, is emptied in the same transaction that anonymizes, merges away, or deletes them: its lines, totals, and answers go. The place stays listed until its validity, says that a patron in it was anonymized, and offers to run the report again. For this the run notes the number of each patron behind the personal fields of its lines. A test on a list (records with a hold of a patron named so) does not tell which patrons it met, so that result is emptied with the first patron anonymized after it.
7. **History.** Keeping, opening, taking as a file, and deleting a result are noted as runs are: who, when, which report, and which personal fields, never an answer or a line. All four are in the History of the account, and keeping and deleting also in that of the report. The daily run notes how many it deleted.
8. **Limits.** Up to 10,000 lines and 4 MB of text a result, and up to 100 results a report. Beyond, nothing is kept and the page says the limit, what it had, and what to do: a filter, or a file; or which result to delete. A result that names more than 100,000 patrons, as a count of the whole library by something personal, is refused in the same way.
9. **Deleting.** Whoever kept a result, or changes the report, deletes it in a second step.
10. **From Koha.** Its stored results stay behind: each is the output of SQL that does not come (corpus, item 11), with any personal data and no record of whose.
11. **Differences from Koha.** A person keeps a result from the page, not only a task of the server. It says the answers, who kept it, and until when. It asks for the permissions of the report, where Koha shows it to whoever runs any. It ends by itself, and with the patron.

| Address | What it is |
|---|---|
| `/equipe/relatorios/estudio/{id}/rodar` | The page of the report, with the list of what is kept |
| `/equipe/relatorios/estudio/{id}/guardados` | `POST` runs the report and keeps its result |
| `/equipe/relatorios/estudio/{id}/guardados/{result}` | One kept result; `POST` asks for another page or a file |
| `/equipe/relatorios/estudio/{id}/guardados/{result}/apagar` | `POST` deletes it |

## Reports by address

> Status: `RS6-06`. Basis: Koha's `svc/report` and `opac/svc/report`, the columns `public` and `cache_expiry` of `saved_sql`, and the preference `SvcMaxReportRows`. Migration 366, which doc 03 did not foresee: the mark, the keys, and what a kept result answers.

A page of the library's site shows the books that arrived this month; a spreadsheet of the city hall reads the loans of the year. In Koha every saved report answers at an address, to whoever signs in with a password, and one marked public answers anybody.

1. **The mark.** A report of the institution answers by address once it is marked for it, on its page, with a validity: 5 or 15 minutes, 1 or 6 hours, 1 day, or 7 days. Whoever changes the reports of the institution marks it. A report not marked does not answer, and a personal one cannot be marked.
2. **The address.** `GET /api/v1/reports/{id}` gives the whole result as the JSON of the [report files](#report-files), item 4: `version`, `title`, `columns`, `rows`, `total`, and `totals`. Each question is a parameter with its name after `q.`, as in the form of the page, repeated for several values. The header `Last-Modified` says when the report ran. It is declared in the [API contract](../opac/api.md), item 18.
3. **Keys.** A program does not type a password. Whoever runs reports creates keys for their own account, on a page of the reports: a name, and a validity of 30, 90, or 365 days. The key is shown once, only its SHA-256 is kept, and it goes in the header `Authorization: Bearer`. It opens the reports by address and nothing else of Elzevir. An account has up to 10, sees the day each was last used, and deletes any at once. A key stops with the account, and when the account may no longer run reports.
4. **What it reads.** What its account reads at that moment: the same branches, funds, and permissions as on the page. A report with a personal field answers only a key of an account with the permission, and never the public.
5. **The public.** An administrator (permission **system**) can mark a report as public, when none of its columns, tests, or orders reads a personal field, and it does not list something of one patron on each line (a patron, a loan, a hold, a line of an account): without a name it is still data of a person. Totals of them can be public. It then answers without a key, with the branches and funds of the administrator who marked it, which the page says before. It stops answering the public when that account loses the permission or is disabled, when a new revision reads what cannot be public, and when somebody who changes the reports of the institution takes the mark away.
6. **Within the validity** the answer is the result kept from the last run with the same answers, the same revision, and the same branches and funds; after it, the report runs again and the new result takes the place of the old one. These are [kept results](#kept-results) in everything: the validity of the library, the emptying when a patron leaves, and the permission asked again. They are listed on the page of the report as kept by address, and are not among the 100 that people keep. A report has up to 20 of them, and the oldest goes for a new one.
7. **Limits.** Those of a kept result, 10,000 lines and 4 MB of text, and those of any run, in time and at once. The public has one run at a time in the whole server, so nobody outside takes the place of the staff. A refusal is an error of the API: `not_found`, `unauthorized`, `forbidden`, `bad_request` with the name of the question, `too_large`, `too_slow`, and `busy`.
8. **History.** Marking and taking the mark away are in the History of the report; creating and deleting a key, in that of the account. A run is noted as on the page, and so is each answer with a personal field, also when it comes from the kept result. The others are not noted one by one, because a page of a site asks every minute.
9. **From Koha.** Its marks do not come, because the SQL they are on does not (corpus, item 11).
10. **Differences from Koha.** No report answers without being marked. A program uses a key that opens only this and ends, where Koha takes the password of an account. The lines are 10,000 and not the 10 that the preference starts with, and the answer says how many there are. A public report cannot have the data of a patron, where Koha publishes whatever the SQL reads.

| Address | What it is |
|---|---|
| `/equipe/relatorios/instituicao/{id}/endereco` | `POST` marks a report, or takes the mark away |
| `/equipe/relatorios/chaves` | The keys of one's own account: the list, a new one, deletion |
| `/api/v1/reports/{id}` | The result |

## Reports on a schedule

> Status: `RS6-04`. Basis: Koha's task scheduler (`tools/scheduler.pl`, `C4::Scheduler`), which hands a saved report to the `at` daemon of the server for one run, and `misc/cronjobs/runreport.pl`, which a cron table repeats. Migration 372. The rules of time are those of the [scheduler of the copies](scheduler.md).

The numbers of the month are asked for on its first day, by somebody who has to remember. In Koha the page schedules one run; a run every month is a line in a file of the server, which nobody at the desk sees.

1. **A schedule** belongs to a report and has a name, the days it runs, the time, and the answers it asks with. The days are any of the week, or one of the month; a month without the 29th, 30th, or 31st runs on its last day. The time is that of the library's clock. A report has up to 10 schedules. A report in SQL has none, because its result is not kept.
2. **Who makes it.** Whoever may run the report, on its page, for one's own account. A schedule belongs to the account that made it, which changes it, pauses it, resumes it, and deletes it; whoever changes the reports of the institution sees those of its reports and pauses or deletes any. A schedule changed in another window while its form was open is not saved over ([interaction patterns](../interface/interaction-patterns.md), 1.10, item 7).
3. **Answers.** The page asks the questions of the report as a run does. A day can also be told by its place: today, yesterday, the first or the last day of last month, the first day of this month, the first or the last day of last year, or the first day of this year. It is read again on every run, so "last month" is always the month before. A report that asks for something personal typed in words, such as the name or the card of a patron, takes no schedule: the answer would stay beyond the record of the patron.
4. **The run** reads the whole report with what its account may read at that moment, and [keeps the result](#kept-results), with all that a kept result has: its validity, its permissions on opening, and its end when a patron in it leaves. It is listed on the page of the report with the name of the schedule. The last 12 results of a schedule stay; an older one goes when a new one comes, and they are not among the 100 that people keep.
5. **Once for each day.** A run is of its scheduled day, and that day is claimed before it starts, in the database. So it runs once, also when the server restarts or the clock goes back for daylight saving time; a time that the clock skips runs at the first minute after. With the server off at the time, the latest day missed runs as soon as it is back, once, however many were missed. A new, changed, or resumed schedule makes up for nothing before that moment. A day claimed more than two days ahead comes from a wrong clock, and the schedule starts over.
6. **Beside the desk.** Runs go one after the other, each within the deadline and the limit of concurrent runs of the Studio ("Report run", items 5 and 7). It takes a place only while another is left for a person; otherwise it waits for the next minute.
7. **When it does not run.** The result of the day says why, with what to do: the account was disabled, no longer runs reports, or lost a permission or a branch that the report reads; the report changed and asks something else; the deadline; the size of a kept result. The next day runs again. After 3 days in a row for a reason that only a person can remove, the schedule pauses and says so.
8. **In view.** Every schedule is on the screen of the tasks of the server (`W4-06`) with its last run, its result, and its next time, and on the page of its report. How many lines the last run gave is told only to an account the result opens for, since that number says something of the branches it lacks; another reads that there was a result. A report with schedules says how many go when it is deleted.
9. **History.** Making, changing, pausing, resuming, and deleting a schedule are in the History of the report and of the account. A run is noted as on the page, by the account of the schedule, with the personal fields it read and never an answer.
10. **From Koha.** The schedules of a Koha live in the server, not in its database, and are not read; the switch list says so (`RS7-05`).
11. **Differences from Koha.** A schedule repeats without a file of the server. It runs with the permissions of an account, asked each time, where Koha runs any SQL with all of the database. A missed run is made up for. The result stays in the library, and sending it is a choice of its own (`RS6-05`), where Koha has no other way out of the page than an e-mail.

| Address | What it is |
|---|---|
| `/equipe/relatorios/estudio/{id}/agendas` | The schedules of a report, and the form of a new one |
| `/equipe/relatorios/estudio/{id}/agendas/{schedule}` | One schedule to change; `POST` saves it |
| `/equipe/relatorios/estudio/{id}/agendas/{schedule}/pausar` | `POST` pauses or resumes it |
| `/equipe/relatorios/estudio/{id}/agendas/{schedule}/apagar` | `POST` deletes it |

## Delivery of a report

> Status: `RS6-05`. Basis: `misc/cronjobs/runreport.pl` of Koha (`--email`, `--to`, `--from`, `--subject`, `--send_empty`, `--format`, `--attachment`, and the upload to a file server) and `tools/scheduler.pl`, which sends the address of the result or the text of it to any address typed on the page. Migration 378.

A result that stays on a page is seen by whoever remembers to look. A schedule can also say who gets it, and Elzevir asks, when it is sent, whether each of them may still have it.

1. **Who gets it.** A schedule names up to 10 accounts and up to 10 destinations. Without any, it keeps its result and nothing else changes. The result is delivered after it is [kept](#kept-results), and never without being kept: what was sent can be opened again while it is valid.
2. **An account** finds the result under "Results sent to me", with the title, the day, the lines, and until when it is kept. One that no longer opens with the permissions and branches of the account says so and does not say how many lines there are. Any account that runs reports can be named for a report of the institution; a report of one's own has only its author to name. With an e-mail address, which each account sets for itself on that page, it also gets a message.
3. **A destination** is an address outside the accounts, such as the secretary of a school or the office of the city: a name, an e-mail address, and whether it is marked for personal data. Only an administrator makes, changes, and deletes one. A deleted destination leaves the schedules that name it. One that someone else changed while the page was open is not saved over ([interaction patterns](../interface/interaction-patterns.md), 1.10, item 7).
4. **The permission is that of the moment.** Before each delivery Elzevir asks for the account what it asks when it opens the result: that it still enters and runs the report, sees the entity and the personal fields in it, and has the branches it was of. Otherwise nothing is delivered to that account, and the schedule says to whom and why.
5. **A result with a patron** has something personal of theirs. By e-mail to an account it is only a link, which asks for the sign-in; no line, no answer, and no file goes in the message (Paulo, 2026-12-23). It goes to a destination only when that is marked for personal data (Paulo, 2026-12-23), and then as a file, since nobody there signs in; the page says so where the mark is put. Without the mark the delivery is refused, and the schedule says which destination and who can mark it.
6. **A result without patrons** goes as a CSV file in the message, when the account of the schedule downloads reports and, for an account, when that one does too; otherwise as a link. A file over 5 MB is a link for an account, and is refused for a destination, with the limit.
7. **The message** has the title of the report, the day, how many lines, and the link, which is of the public address of the server; without one it says where in Elzevir the result is. The title of a report is written by a person and goes in the message, so the page asks for none that names a patron.
8. **An empty result** is kept and is delivered only if the schedule asks for it. By default it does not go.
9. **When the e-mail does not go**, Elzevir tries again every round for a day, and then says so on the schedule. Without a mail server in the configuration the page offers no destination and says what is missing; the accounts still find their results.
10. **What became of each delivery** is on the page of the schedule: to whom, when, and how, or why not. It stays with the kept result and goes with it.
11. **History.** Each delivery is noted in the History of the report, to which account or destination, with the personal fields the result has. Destinations have their own History, with who marked them for personal data.
12. **When a patron leaves**, a result that has something of theirs is emptied, here as on the page. A file already sent is out of the reach of Elzevir; the screen of a destination marked for personal data says so.
13. **Differences from Koha.** Koha sends to any address typed on the page, with the patrons in it, as the user of the database. Here the address is of an account or of a destination an administrator made. Upload to a file server is not built: a result [by address](#reports-by-address) is what another system reads.

| Address | What it is |
|---|---|
| `/equipe/relatorios/entregas` | The results sent to the account, and its e-mail address |
| `/equipe/relatorios/destinos` | The destinations of the institution |

## Reporting Studio • first analytical surface

The fields and sources below are those of format version 1 and of the SQL
mode. Where the text says **preview sample**, it speaks of a query written in
SQL. A template opens its report converted to blocks, and what each block
offers is in "Block editor". The words for choosing an output, a group, a
measure, and a term by name in the form that wrote version 1 left with it
(`RS3-05`).

The v1 inventory dictionary is the shared catalog for the block palette,
SQL field lookup, isolated projection and its permitted integer operations.
Previews and downloads preserve the selected column order. JSON retains
numeric values and NULL for computed expressions. Saved v1 identifiers and
the order of the five fields in the dictionary are stable.

The item preview uses the `inventory_v1` relation. Each row corresponds
to one institution item, including withdrawn items. The required integer
fields are `item_id`, `instance_id`, `home_branch_id`,
`holding_branch_id`, and `withdrawn` (0 or 1). Both Item projections map every
nonzero withdrawal code to 1, including imported codes, so filters, charts
and exports use the same flag. The sample contains
at most the first 1,000 items in ID order. The page reports when the collection
extends beyond the sample. A run returns up to 100 rows and indicates
truncation. Preview aggregates count only the sample. All of this is of a
query written in SQL.

The **Item bibliographic relationships** template starts a version 2 block draft.
Its `inventory_v2` source adds a required `work_id` and a nullable `hub_id`
to the same five inventory fields. One row still represents one Item. An Item
belongs to one Instance, that Instance belongs to one Work, and the Work may
refer to one Hub. Items whose Work has no Hub keep their row with a NULL Hub.
Use `count(DISTINCT instance_id)` and `count(DISTINCT work_id)` for the number
of represented Instances and Works in the preview sample. Entities with no
sampled Item do not contribute. Existing v1 reports keep their five fields.

**Hubs without Works** opens a version 7 block report over `hubs_v1`. Its
required `hub_id` identifies one catalog Hub. `has_works` is 1 when any
Work refers to that Hub through the catalog's expression relationship, and 0
otherwise. The template starts with `has_works = :value` and value 0. Clearing
the filter includes every Hub, once per ID, regardless of the number of Works
or Items. 

**Holdings by Hub** opens version 15 on `hub_holdings_v1`. Each catalog Hub
appears once in `hub_id` order. Follow its Works through `works.hub_id`,
then their Instances and Items. Count each entity once at its own level,
even when it has no children. Works without a Hub do not contribute.
The four integer measures are `work_count`, `instance_count`, `item_count`
and `withdrawn_count`. Total Items include withdrawn Items. Missing
descendants count as zero. `has_items` is 1 for any Item and 0 otherwise. The original `hubs_v1` remains unchanged.

**Holdings by Work** opens a version 13 block report on
`work_holdings_v1`. Each row represents one Work, ordered by `work_id`.
The optional `hub_id` is NULL for a Work without a Hub. Counts are
integers and are zero when there are no matching descendants.

- `instance_count` counts all Instances of the Work, even empty ones.
- `item_count` counts all Items on those Instances, including withdrawn Items.
- `withdrawn_count` counts the subset whose withdrawal flag is nonzero.
- `has_items` is 1 when `item_count` is positive and 0 otherwise.

**Work holdings summary** opens an editable By column report on the same
source. In order, show the number of Works, total Instances, total Items,
withdrawn Items, mean Items per Work and maximum Items on one Work.
Include Works without Instances or Items in the denominator. Withdrawn
Items are already included in the Item total. With no matching Works the
count is zero and the other five measures are NULL. Opening the template
requires Studio access alone and neither runs nor saves a report.

For example, compare Works with and without Items in the preview sample.

```sql
SELECT has_items, count(*), sum(instance_count), sum(item_count), sum(withdrawn_count)
FROM work_holdings_v1 GROUP BY has_items
```

Work filters select whole Works. If one Instance matches an identifier
type, the totals still include every Instance and Item of that Work.
Repeated credits, subjects and identifiers never multiply these counts.
A SQL preview covers up to 1,000 Works and counts all their descendants.
 For presence
alone, `works_v1` can stop at the first Item.

**Holdings by Instance** opens a version 14 block report on
`instance_holdings_v1`. Each row represents one Instance, ordered by
`instance_id`. The row includes its `work_id` and nullable `hub_id`.
The same `item_count`, `withdrawn_count` and `has_items` measures apply
to this Instance alone. An empty Instance has three zeros. A Work with
no Instances contributes no rows. 

For example, select Instances with an ISBN and more than a given number
of Items. Two ISBNs on one Instance still produce one row. An ISBN on a
different Instance of the same Work does not qualify this one.

```sql
SELECT instance_id, work_id, item_count, withdrawn_count FROM instance_holdings_v1
WHERE has_any_identifier_kind(instance_id, 1) AND item_count > :value ORDER BY instance_id
```

Work filters such as subject or contributor apply to the parent Work.
A SQL preview samples up to 1,000 Instances and counts all their Items.
Compare totals across both holdings reports with blocks, since two samples
can cover different parts of the catalog.

**Works without Items** and **Instances without Items** open editable block reports
with `has_items = :value` and a starting value of zero. The `works_v1` source
exposes `work_id, hub_id, has_items`, including Works with no Instances. The
`instances_v1` source exposes `instance_id, work_id, hub_id, has_items`,
including Instances without Items. A missing Hub is NULL. The flag is one if
any Item exists, including a withdrawn Item. The first column identifies each
source row and determines its order. Filters can use the flag even when omitted
from the output. A SQL preview samples the first 1,000 source entities. 

**Relationships between Works** opens a version 11 block report on
`work_relations_v1`. Each row represents one stored link from `work_id`
to `related_work_id`. For example, the translation points to its original.
The report keeps each stored position, including repeated links, in
`work_id, relation_position` order. It adds no inverse links and does not
follow a link through another Work. Works with no outgoing links contribute
no rows.

`relation_kind` is the numeric filter value. `relation_property` is the
local name of the corresponding BIBFRAME property.

| Kind | Property | Meaning of the source Work |
| ---: | --- | --- |
| 1 | `translationOf` | Translation of the target |
| 2 | `derivativeOf` | Adaptation of the target |
| 3 | `partOf` | Part of the target |
| 4 | `supplementTo` | Supplement to the target |
| 5 | `continues` | Continuation of the target |

An unknown kind retains its number with a NULL property.
`related_has_items` is 1 if any Instance of the target
has an Item, including a withdrawn Item, otherwise 0. Several Items never
multiply a link. To compare links with
distinct source and target Works in the preview sample, run

```sql
SELECT relation_property, count(*), count(DISTINCT work_id), count(DISTINCT related_work_id)
FROM work_relations_v1
GROUP BY relation_property
```

**Works by related Work**, **Instances by related Work** and **Items by
related Work** start with a filter on the destination of a direct link.
Enter the local `related_work_id` from **Relationships between Works**.
For example, to find copies of Works pointing to either of two originals,
set the run parameter to the first original's ID and use 23 for the second.

```sql
SELECT item_id, work_id FROM inventory_v2
WHERE has_any_related_work(work_id, :value, 23) ORDER BY item_id
```

This filter accepts any stored kind, including an unknown one. It follows
only outgoing links. A translation matches its original's ID. The original
does not automatically match the translation's ID. A shared Hub alone
does not qualify either Work. Use the detail report to inspect link kinds.

Each qualifying Work, Instance or Item appears once at its own grain even
when several links match. Combine two filters with AND to require both
destinations. A Work without links matches none. This predicate shares
the 16-operand budget and is available on `works_v1`, `work_holdings_v1`,
`instances_v1`, `instance_holdings_v1` and `inventory_v2`. Changing from another ID domain resets the list to
`:value`. Only integer operands and the parameter marker enter a definition.

To find translations without specifying the original, start from **Works by
related Work** and test the kind of the link instead of its target.

The following query selects translations and adaptations regardless of
their destination.

```sql
SELECT work_id FROM works_v1
WHERE has_any_relation_kind(work_id, 1, 2) ORDER BY work_id
```

Each outgoing link qualifies by its stored integer kind, including unknown
positive codes. The filter shares the 16-operand budget and `:value` binding.
It selects the parent once even if several links match. Incoming links do
not qualify. Negation includes Works with no outgoing links. Combining this
filter with a separate target filter can match two different links.

The existence check uses an index on `(work_id, kind)`. The target-first
index still serves lookups by destination. The upgrade builds the new
index from the existing positions without modifying link data.

To require a particular link, name its target and its kind together.

Both values must occur on one outgoing link. For example, this query finds
Items of translations of the Work whose ID is supplied at execution.

```sql
SELECT item_id, work_id FROM inventory_v2
WHERE has_work_relation(work_id, :value, 1) ORDER BY item_id
```

A translation of Work 7 that is also part of Work 8 does not match
`has_work_relation(work_id, 8, 1)`. Repeating a matching link still counts
the parent once. Codes match the stored integer exactly, including unknown
positive codes. Use positive integers for both fields or replace one with
`:value`. Each distinct ordered pair costs two of the 16 shared operands.
Combine pairs with AND or OR. Use `has_any_related_work` for any kind.

For `has_work_relation`, rejecting an absent kind must not require reading
every repeated link between the same two Works. The target index covers
destination, source and kind, in that order. Its leading columns also
serve incoming references and `has_any_related_work`. Upgrading rebuilds
only this index in the migration transaction. All positions, including
repetitions, the catalog digest and saved reports remain unchanged.

**Identifiers by Instance** opens a version 12 block report on
`instance_identifiers_v1`. Each row is one stored `bf:identifiedBy` entry
on an Instance. Order by `instance_id, identifier_position`. Positions may
have gaps. Repeated entries keep separate positions. An Instance without
an identifier contributes zero rows. Neither the presence nor the number
of Items changes the result.

`work_id` follows the Instance's required `bf:instanceOf` link.
`identifier_kind` is the stored integer. `identifier_class` uses the same
local BIBFRAME class name as RDF export. The codes are 1 Isbn, 2 Issn,
3 Lccn, 4 Ean, 5 Local, 6 Doi, 7 Ismn and 8 OclcNumber. An unknown code keeps its
number and yields NULL for the class. Only the class name enters the
text projection. Identifier values and qualifiers stay outside Studio.

For example, compare occurrences with distinct Instances and Works by
class within the preview sample.

```sql
SELECT identifier_class, count(*), count(DISTINCT instance_id), count(DISTINCT work_id)
FROM instance_identifiers_v1 GROUP BY identifier_class
```

The first stored entry on each Instance has `is_first = 1`. This flag is set
before filtering.
To count represented Instances in a filtered sample, use
`count(DISTINCT instance_id)`. To filter by kind, compare
`identifier_kind` with `:value`.

**Works by identifier type** starts from `works_v1`. Choose one or more
types on the Work's Instances. Repeated identifiers, multiple matching
Instances and multiple Items still yield one Work. An Instance can match
even if it has no Items. For example, find Works with an ISBN on at least
one Instance and no DOI on any Instance.

```sql
SELECT work_id FROM works_v1
WHERE has_instance_with_identifier_kind(work_id, 1)
AND NOT (has_instance_with_identifier_kind(work_id, 6)) ORDER BY work_id
```

One list matches any selected code. Separate conditions joined with AND
can match different Instances of the same Work. A negated condition also
includes Works with no Instances. To require both types on the same
Instance, use the Instance template below. The Work filter accepts the
same codes and `:value` within the shared 16-operand limit. It is available
on `works_v1` and `work_holdings_v1`.

**Instances by identifier type** and **Items by identifier type** filter
`instances_v1` and `inventory_v2` by the types on each Instance. Choose
one or more types by name or enter their numeric codes. The first choice
replaces a lone `:value`. Select the parameter again to include it alongside
literal codes. The shared limit of 16 operands includes Work filters too.

```sql
SELECT item_id, instance_id FROM inventory_v2
WHERE NOT (has_any_identifier_kind(instance_id, 1)) ORDER BY item_id
```

This lists Items whose own Instance has no ISBN, including Instances
without any identifier. An ISBN on another Instance of the same Work
does not affect the result. Repeated or multiple matching identifiers
keep each Instance or Item in the result once. Use **Identifiers by
Instance** to count the entries themselves. Only the stored kind is
tested, so a match does not certify the validity of the identifier.

**Languages by Work** opens a version 10 block report on `work_languages_v1`.
Each row represents one ordered content language (`bf:language`), keyed by
`work_id, language_position`. A Work with no content language contributes no
rows. Languages qualified by part, including the original of a translation,
remain separate. The first stored position for each Work has `is_first = 1`.
Order implies no language priority.

`language_id` is the local term ID. `language_code` shows a catalog code such
as `por` if it consists of three lowercase ASCII letters in the language
vocabulary. Other values appear as NULL and keep their row and ID.
Use `language_id` for integer comparisons. Both editors support presence tests
on the code. The block editor labels the field selector by condition and only
offers fields compatible with the selected operator. SQL can group by code
and count entries or distinct Works.
Repeated entries count separately. A Work with two different languages
contributes once to each language's distinct Work count. Compute the overall
distinct count separately. SQL aggregates cover the preview sample only.
Keep arithmetic and numeric comparisons separate from code expressions.
For filters combining code presence and integer comparisons, use the
block-compatible form, including the complete key in `ORDER BY`.

```sql
SELECT language_code, count(*), count(DISTINCT work_id)
FROM work_languages_v1
GROUP BY language_code
ORDER BY language_code
```

**Catalog subjects** opens a version 9 block report on `subjects_v1`. Each
local `subject_id` appears once, including subjects without a Work. Equal
heading text can refer to different IDs. The `subject_kind` code follows
the catalog (1 topic, 2 place, 3 person, 4 title, 5 genre or form, 6 temporal
term, 7 organization, 8 meeting, 9 family). The optional `thesaurus_id` and
the `is_uncontrolled` flag have the same meaning as in subject assignments.
`has_assignments` is 1 when at least one Work uses this ID as a subject.
Filter on 0 to find unused subjects. A contribution by a related Agent
does not count as a subject assignment.  Heading text and authority
record identifiers stay outside the projection.

**Subject assignments by Work** opens a version 8 block report on
`work_subjects_v1`. One row is one stored `bf:subject` assignment, keyed by
`work_id, subject_position`. Repeated assignments of the same subject retain
their positions. In a preview grouped by `subject_id`, `count(*)` counts
assignments and `count(DISTINCT work_id)` counts represented Works. A Work
with no assigned subjects contributes zero rows. `thesaurus_id` is the optional
local vocabulary term ID. `is_uncontrolled` is the catalog flag for an
uncontrolled index term. An ordinary heading can also have no thesaurus.
 The source contains only integer identifiers and the flag.

**Works by subject**, **Instances by Work subject** and **Items by Work subject**
start with a membership filter on the local ID of a catalog subject. Its
blocks can compare the heading instead, which finds a subject by its words.

A list has local catalog subject IDs (`subjects.id`) and can include `:value`. Literal IDs
are saved with the report. There are up to 16 operands per list and 16 distinct
operands per query. Matching any selected ID includes the parent once, even
when several subject assignments match. An unassigned Work fails this test.
The SQL equivalent on `works_v1`, `work_holdings_v1`, `instances_v1`,
`instance_holdings_v1` and `inventory_v2` is
`has_any_subject(work_id, 17, 23)`. Use the same expression in Boolean filters
or aggregate queries. Preview examines the usual first 1,000 parent rows.
Reports of blocks and their files apply the filter across the complete source.

**Works by Agent**, **Instances by Work Agent** and **Items by Work Agent**
start with a membership filter on the local ID of an Agent (`agents.id`), and
their blocks can compare its heading instead. All catalog Agents count, even
those without a primary contribution. The filter determines which
contributions count. A subject with the same number belongs to a separate list.

The predicate
`has_any_agent(work_id, :value, 23)` checks all contributions to the Work,
including secondary contributions and those without a controlled role.
A Work with several matching credits appears once. At Item grain each of its
Items appears once. A Work without contributions fails the predicate.

On `instances_v1` and `instance_holdings_v1`, each filter follows `bf:instanceOf` to the Instance’s Work.
A matching Work with two Instances contributes two rows, even if one has no
Items and the other has several. A Work without Instances contributes zero
rows. Use `work_id` as the first argument and order by `instance_id` when
converting the SQL to blocks.

To restrict the search to `bf:PrimaryContribution`, test the primary flag of
the same contribution. The SQL predicate
`has_any_primary_agent(work_id, :value, 23)` requires the selected Agent and
the primary flag on the same contribution. A secondary credit alone fails
even when a different Agent has the primary credit. Several matching primary
credits still select a Work or Item only once.

**Works by contribution role**, **Instances by contribution role** and
**Items by contribution role** test the Work's `bf:contribution` links for
any selected `bf:role`. Use `has_any_role(work_id, :value, 23)` in the same
three sources as the Agent filter. The arguments are local `role_id` values
from **Contributions by Work**. Each Work, Instance or Item qualifies once, even with
several matching credits. An absent role or a term from another vocabulary
cannot match. The shared limit of 16 operands includes role IDs.

A separate Agent condition and role condition can match different credits
on the same Work. To require the same credit, choose **Work credits this
Agent in this role** in the Work, Instance or Item editor. Pick one Agent
and one role. For example, `has_contribution(work_id, 7, 8)` requires Agent
7 to have role 8 on a single contribution. A role on another Agent's credit
cannot qualify the Work. Repetition does not multiply the parent rows.
The normal Relator vocabulary check applies.

Each distinct pair costs two of the 16 operands. Either ID may be the run
parameter `:value`. Supply a positive local ID for the other. Multiple pairs
can be combined with AND or OR. To count individual credits, filter
`agent_id` and `role_id` together on `contributions_v1` instead.

**Works by language**, **Instances by Work language** and **Items by Work
language** start with the same ID list editor. Use the local `language_id`
shown in **Languages by Work**. For example, `has_any_language(work_id, :value, 23)`
selects a Work with either requested content language. Only assignments to
terms in the language vocabulary count. A term with a missing or malformed
code can still match by ID. An original language recorded separately for
a translation does not qualify. A Work without an assignment fails the test.

The predicate is available on `works_v1`, `work_holdings_v1`, `instances_v1`,
`instance_holdings_v1` and `inventory_v2`.
Repeated assignments or several matching languages include each Work, Instance
or Item once at the selected source's grain. Use two predicates joined by AND
to require both languages. Switching from Agent or subject IDs to language IDs
resets the list to `:value`.

Combine these filters with AND, OR or NOT. All membership filters share the
16-operand query budget. Each distinct combination of predicate and operand
counts once. For example, testing the same ID for any contribution and for
a primary contribution uses two operands.

**Bibliographic Agents** opens a version 6 block report over `agents_v1`. Each
row represents one stored catalog Agent, ordered by `agent_id`, including Agents
with no Work contribution. `agent_kind` is the catalog's stable integer code
(1 Person, 2 Organization, 3 Meeting, 4 Family). `has_contributions` is 1 if
any Work credits the Agent, otherwise 0. Multiple roles or Works still count
as one Agent.  Names and authority record identifiers are outside
this projection.

**Contributions by Work** lists one row per stored contribution in
`contributions_v1`. Its row key is `work_id, contribution_position` in ascending
order. Positions are local to a Work. `agent_id` identifies the bibliographic
Agent, `role_id` is the local controlled role ID, and `is_primary` is 0 or 1.
A free-text-only role yields NULL for `role_id`.  A SQL preview samples the first 1,000 contributions, even if they belong to one Work.

For example, this SQL counts distinct participating Agents and contributions
to the selected Work in the preview sample. The same Agent in two roles adds
one to the first count and two to the second.

```sql
SELECT count(DISTINCT agent_id), count(*)
FROM contributions_v1
WHERE work_id = :value
```


**Value is missing** and **Value is present** test an optional field of the selected
source with `IS NULL` and `IS NOT NULL`. Both work without a parameter and
compose with other conditions. For example, a Work can have a missing Hub,
while the identifier of a row in the Hub source is always required. Zero
counts as a present value. The same predicates round-trip through the SQL editor.

**Yes (1)** and **No (0)** compare a binary field with a fixed value.
Choose a field in the condition. For example, combine **No (0)** on
`withdrawn` with **Equals parameter** on `home_branch_id` to list the
Items still in the collection at the selected owning branch. Changing
the branch leaves the withdrawal condition intact. Saving or transferring
the blocks keeps the choice and omits the run parameter.

Supported fields are `withdrawn`, `has_items`, `has_works`,
`has_contributions`, `has_assignments`, `is_primary`, `is_uncontrolled`,
`is_first` and `related_has_items` where published. Accept exactly
`= 0` and `= 1` on those fields when converting SQL, including the
**Withdrawn items** template. The blocks use `is_no` and `is_yes`.
Keep `= :value` parameterized even when the current value is zero or one.
Reject fixed comparisons on IDs, amounts and counts, and preserve the
query on conversion failure. Apply the same conditions to the lines and the
files. In a summary, apply both the fixed condition and the
parameter before counting by group.

The form of circulation, patrons, and funds is the one that is left ("One
editor for the reports of the catalog", item 4), and the next three
paragraphs are about it.

**Compare a field** lists only fields with at least one comparison in
the current source. Choosing one narrows the palette to its supported
comparisons. Operator search narrows those choices further. Applying or
dropping a comparison uses that field, even on an existing condition.
With **All operators**, keep the existing field when compatible. The
chooser and search never edit the definition or enter its history.
Reapplying a condition that leaves the definition unchanged preserves both
undo and redo. A different edit after undo clears redo.
Escape in the search clears both filters and keeps focus in the search.
After undo, redo or removal, if the apply button is disabled by the
filters, focus the search so the operator can recover by keyboard.

**Find an operator** filters the block palette by its displayed name (ignoring
case and accents) or by an exact comparison symbol such as `<=`. Press Enter
to focus the first match. Selecting an operator and applying it to a condition
are separate actions. Clearing the search restores the full palette.
Underline the selected operator even after focus moves to the condition.
Changing the selection must leave the buttons in place.

**Find a column** narrows the available choices by label or field ID.
Words match in any order, ignoring case and accents. Selected columns stay
visible in their current order.  Enter focuses the first
available match. Escape clears the search. Searching leaves the definition,
undo history and preview unchanged. 

A summary filters first and then applies each operation to its own field.
Both counts ignore NULL and include zero. Without grouping, an empty
selection returns one row of zeros. With three items linked to two Works,
distinct counts of item ID and Work ID return 3 and 2. Counting present Work
IDs returns 3. No joins are introduced.

A summary groups by zero or more distinct fields of its source. For example,
group by owning branch and withdrawal flag and count distinct item IDs and
Work IDs. Each combination gets its own totals, even if a Work appears at
several branches. Never add these distinct Work totals to estimate the
number of Works in the collection.

Filter first. Show one row per combination, with the keys first
in the chosen order. SQLite sorts each key ascending. Missing values group
together only when the other keys also match. Counts
still ignore NULL operands within a group. An empty selection produces no
groups. In version 1, `group_by` is absent without keys, a field name for one
key, and an ordered array for several.

For holdings, **Sum**, **Average**, **Minimum** and **Maximum** apply to
Item and withdrawn Item counts per Hub, Work or Instance, Instance counts
per Hub or Work, and Work counts per Hub. Identifiers,
flags and positions can group results but cannot be measured this way.
Count zero holdings as zero. Ignore NULL operands. For an empty selection,
return NULL for each numeric measure without grouping and no grouped rows.
Average divides the sum by the number of non-NULL observations. Refuse
integer sum overflow.

Measures can mix operations, each with its own field, and the same field can
appear with different operations. Version 1 rejects identical pairs and more
than 16 output columns including grouping keys, the isolated SQLite limit.

On Work holdings, `COUNT(work_id), AVG(item_count), MAX(item_count)`
counts Works and reports the mean and maximum number of Items per Work.
Read each required field once per source row. Each measure retains its own
NULL, distinct and empty-result semantics. Keep the scalar `count` operation
for existing reports. By column uses an ordered array under the same key
with one operation per entry in `columns`. Reject mismatched lengths.

Blocks support `COUNT(field)`,
`COUNT(DISTINCT field)` and, on quantities, `SUM`, `AVG`, `MIN` and `MAX`.
Ungrouped summaries have no ordering. Grouped projections start with bare
fields that must match GROUP BY and ascending ORDER BY in order and length.
Aliases, `COUNT(*)` and HAVING stay in SQL.
Saving, revision transfer and downloads preserve the operation or its
result.

When converting a SQL filter to blocks, evaluate comparisons and presence
tests first, then `NOT`, then `AND`, then `OR`, as SQLite does. For example,
`withdrawn = :value OR home_branch_id = :value AND NOT item_id = :value`
keeps every item matching the withdrawal flag. Parentheses around the first
two comparisons apply the item exclusion to both branches instead. Preserve
explicit groups and the order of operands. Reject incomplete conditions and
trees beyond the existing block limits, and leave the query as it is.

When a SQL draft cannot be converted to blocks, the editor identifies a
part the converter cannot represent, such as aggregation, the source,
the filter or the ordering. For a specific token or missing input, the message
links to its one-based line and column in the SQL draft. With JavaScript enabled,
following the link places the caret there. The query remains available for editing.

In the block editor, each integer field can be compared with the run parameter
using `=`, `<>`, `<`, `<=`, `>`, or `>=`. For example, choose **At most the parameter**
on **Item ID** to include the item at the cutoff. Converting SQL to blocks also
accepts `!=` for inequality.

Institutional access to the preview requires an explicit grant. A written
query also requires the SQL grant. Every run checks the account again.
SQL uses an isolated projection, keeping what an operator writes away
from the library database. No patron data is copied. See ADR 0009 and the
matrix in `docs/evidence/reports-studio/` for coverage and remaining milestones.

On the new-report screen, open **Report templates**. **Find a template**
matches all typed words anywhere in the displayed title, in any order,
ignoring case and accents. Search only the choices already on the page.
Keep the original order, related hints and selected branch. Count each
branch action separately. Announce the match count or explain how to
clear an empty search. Enter focuses the first match without opening it.
For a branch action, focus the branch selector first. Escape or **Clear**
restores every choice and returns focus to the search. Without scripts
the full permitted list remains available.

Choose a branch by name for the two branch-specific detail reports.
**Items by owning branch** filters on the item’s home branch. **Items by holding
branch** filters on its current holding branch. Each draft uses the selected branch ID
as its integer run parameter and includes
active and withdrawn items, ordered by item ID, and shows the instance, owning and
holding branches, and withdrawal flag. Saving records the
definition. Enter the branch ID again when reopening it.

**Holdings by owning branch** and **Holdings by holding branch** open
editable summaries over all Items in `inventory_v2`. Group by
`home_branch_id` or `holding_branch_id`, respectively. Show each represented
branch ID in ascending order with its Item count, distinct Instance count
and distinct Work count. Include withdrawn Items. An empty inventory yields
no groups. A shared Work or Instance counts once in each matching branch,
so adding branch counts can overstate collection-wide distinct totals.
Neither starting definition needs a branch parameter or SQL permission.

When a visual report groups by `agent_kind`, `subject_kind`,
`identifier_kind` or `relation_kind`, or by a yes or no, show the name in
the language of the interface, on the page and in the file, as every other
value of a report. An unknown code is shown as it is, and a missing value
is an empty cell. Results of a query written in SQL, and stored
definitions, keep the codes.

For every owning or holding branch grouping key, including keys after the
first, show the number and the name of the branch in two columns, on the
page and in the file. Grouping and distinct counts always use the number.

**Withdrawn items** requires SQL permission. Its preview lists one row per withdrawn
item in the sample, ordered by item ID, with the instance and both branches. The
withdrawal condition is part of the SQL and stays in the saved revision.

The private library shows when each report’s current revision was saved (UTC).
Choose **Recently saved** to see the latest edits first. Reports saved in the same
second appear in title order, including across page boundaries.

In **My reports**, match a literal part of the title without regard to
case or accents. Treat consecutive spaces as one and keep punctuation
literal. Preserve spelling in saved titles and the search box. A query
containing only combining marks must not match the entire library.
Show the number of accessible matches after all filters, before paging,
and the current page out of the total. Keep the no-match message for
empty results. Category selection remains exact.

When a title, method, category or favorites filter is applied, offer
**Clear filters** even on an empty result. Return to the first page of
My reports with the last submitted order and page size. This navigation
works without JavaScript and follows the editor's draft warning rules.

**Leaving the editor.** With JavaScript, request the browser's native
confirmation before leaving a page with local edits to the title, the
blocks or the SQL. Compare with the editor as
loaded. Undoing or reverting all edits clears the warning. Runtime inputs,
file options and searches alone do not change the report definition.

An intentional editor submission that replaces the page starts a new
baseline, including preview, conversion and save. A file download must
leave the guard active. The browser controls whether to show the dialog
and requires prior interaction. Do not persist drafts in browser storage.

**My recent runs.** On the new report screen, show up to 20 successful
Studio operations by the signed-in operator, most recent first by audit
sequence. Include UTC time, editor, operation and output format. Count
each prepared preview, page of a report and file once. A prepared download does not imply delivery to the browser.
Opening, converting, saving, downloading a definition and refused requests
do not count. If the audit write fails, withhold the prepared response.

Use the institution audit as the only history. Record an ID and revision
only for a matching current definition owned by the operator. Treat edits,
stale or foreign IDs, incoming copies and unsaved definitions as drafts.
Never store titles, SQL, block text, parameters, result values or filenames
in the event. The list does not grant access to any definition or result.

Link a saved run to its exact revision in Revision history when the
operator can still inspect it. Check ownership, SQL and source access
when listing and again on opening. Drafts and inaccessible revisions
remain plain text. A newer save does not redirect a link to the latest
definition. Opening history never executes the report, restores inputs
or adds another run.

**Private categories.** In My reports, assign one optional category to a
saved report. Trim outer spaces and keep spelling and case. Empty clears it.
Reject control characters and names longer than 60 Unicode characters.
Suggest distinct names from the owner's currently accessible definitions
before filtering or paging. Combine the exact category with favorites,
title and method. Keep the active filter available even after its last
match leaves it.

Use the same ownership, source permissions, CSRF and revision guarantees as
favorites. Categories survive edits and stay out of copies and transfers.
Record only the report ID and whether a category was set in the audit.
Changing one preference never overwrites the other.

During an in-place update, announce that saving is in progress and mark
favorite and category actions unavailable. Keep the fields editable.
Do not queue or send additional submissions. If one is attempted, explain
that it was not sent and keep the notice after the list refreshes. Restore
the actions after success or failure and allow an explicit retry.
After a successful refresh, confirm the submitted category update or
favorite addition or removal, even if the row leaves the filtered list.
Keep any notice about a separate unsent action alongside the confirmation.

When a favorite or category refreshes the list in place, keep pending
search text, filters, order and page size, including changes made while
waiting. Keep focus, caret position and selection direction in the search
field and in a category input when its row and text survive the refresh. Use only
category options still offered by the server. Pending filters take effect
on the next search.

**Private favorites.** In My reports, mark or unmark a saved report by
keyboard. Favorites only combines with the title and method filters before
sorting and pagination. Keep the search, order and page size after each
change. Clamp the page when the last match leaves it and leave the filter
available when no favorites match.

A favorite belongs to the private definition. It survives renaming and
editing without changing the saved time, consuming a revision or affecting
other reports. New reports and copies start unmarked. Transfers omit
favorites. Set the requested state explicitly so a retry cannot reverse it.
Only the signed-in owner may change a currently accessible report, using
a CSRF-protected POST. Recheck the current definition and its SQL, branch
or fund access on the writer. Record the report ID and requested state in
the staff audit without the title, query, parameters or results.

Saved definitions are private to the account and institution. Each save
records a revision with the mode and original text or validated tree. The
parameter value is excluded. Editing an existing definition requires the
expected revision. Opening and saving revalidate access. Initial limits are
100 reports per account and 100 revisions per report. The audit records the
operation without its text.

On a saved report, **Revision history** opens the current definition and
lists accessible revisions newest first with their mode and date in UTC.
Selecting a revision shows the SQL or block JSON as it was saved. The title
shown is the current one. This is a private read-only view. History requires
access to the current report, and each SQL revision also requires SQL
permission. **Open current report** returns to the editor.

On an older revision, **Edit from this revision** opens its blocks or SQL
under the current report title. Staff can preview, edit, or leave the draft.
Saving appends a revision to that same report and preserves its history.
If someone saves a newer revision after the editor opens, saving the
older draft reports a conflict.

In the library, **Make a copy** opens a new draft from the revision shown
in the list. In history, it uses the selected revision. The draft carries
that revision's mode and definition. The operator chooses a new name and
saves a private report with its own history at revision 1. Opening
revalidates access to the report and revision. Saving uses the same
permission, unique-name, and report limit rules as manual creation.

**Share the current definition.** In history, a private owner with export
permission can grant an individual active Studio account in the institution
access to the current revision by exact login. Review the title and definition,
including any operator-written text, before sharing. The owner can see and
revoke individual grants even after losing export permission. Require CSRF,
ownership and the displayed revision for both actions. Reject stale requests,
self-sharing and inaccessible recipients without listing accounts. Limit each
report to 20 recipients and each account to 100 incoming definitions.

**Shared with me** lists accessible titles and revisions separately from the
private library. Opening rechecks the grant, revision and both accounts'
current Studio, source and SQL rights, plus the owner's export permission.
Open only an unsaved draft in the recipient's own scope. Never execute on
open or grant access to the original, its history, results, parameters,
favorites or category. Saving a copy follows ordinary private limits.
Revoking blocks future opens. Saving a new revision removes all grants
atomically. Neither action recalls material already received. Audit the
report, revision, recipient ID and action without the login or definition.

**Download definition** in history exports the selected revision to
`report-definition.json`. This requires export permission and access
to the revision. The JSON includes the format version (1), current name,
and block or SQL definition. It contains operator-written text, which
should be reviewed before sharing. Results, execution parameters,
identities, and history are excluded. For example, a definition listing
IDs in order can be transferred in this format.

```json
{"version":1,"name":"IDs dos exemplares","definition":{"blocks":{"version":1,"columns":["item_id"],"filter":null}}}
```

On the page of the Studio, **Import definition** accepts a JSON
file of up to 32 KiB. The studio validates its version, fields, and
definition. SQL requires the corresponding local permission and is
validated against an empty projection. Import opens an editable private
draft. Only **Save as private** creates the report, subject to local
name and quota rules.

In every fixed report, each measure can open as a bar chart. The
ranking uses all groups in the query and shows up to 12 per measure in
descending order, with an indication of the remaining groups. It is
computed before creating the synthetic total row. The table and chart use
the same read.

In the form and beside a query in SQL, label the displayed output as belonging to the
previous run when the draft, parameter, dates or fund inputs change. Keep the
output readable. The choice of operator, the report title and the CSV
settings do not change the displayed results. Editing alone never runs or
saves a report.

CSV defaults to a comma separator and UTF-8 without a byte order mark.
Under **CSV options**, staff can select a semicolon separator and a UTF-8
byte order mark independently. A mark, when selected, precedes the header
once per file. TSV always uses tabs. Both formats use CRLF.
A search with no matches produces only a header in those formats.

## Block editor

> Status: `RS3-01` to `RS3-05` ([doc 03](../../architecture/03-reconstruction-strategy.md), "Report Studio: phases R1 to R4"). Basis: [ADR 0027](../../adr/0027-compiled-report-queries.md), "Decisions on the open questions", item 1, and the [block editor proof](../../evidence/reports-studio/r0-block-editor-proof.md). The form editor stays for what "One editor for the reports of the catalog", item 4, lists.

1. **Library.** The editor is Blockly 13.5.1, served by Elzevir itself from `/static/blockly/`, with no outside address. The file is the one the project publishes, unchanged, with its license (Apache-2.0) beside it. It is about 650 KB, so only the page of the editor asks for it.
2. **Security policy.** The editor works under the policy every staff page has. It needs no exception for inline style, no hash, and no `data:` image. If a new version of the library breaks this, the set-up of the editor changes, never the policy. The set-up is one script, `elzevir-report-blocks.js`, and every editor starts through it.
3. **Style.** The library adds its rules to the page as inline style, which the policy refuses. The editor turns that off and the same rules come from a style sheet file, generated from the library and never edited by hand. The arrow of a list is read from a file too, and the direction of the text of a warning is set by script, not as an attribute. The proof of phase R0 did not open a warning, so it did not see this last one.
   Firefox counts an SVG animation of the radius or the opacity of a shape as inline style, and Chromium does not. The library draws one, a ring where two blocks join, so blocks join without the ring in every browser.
4. **What is off.** Sounds and the library's free comments on blocks. A comment on a block would have no place in a report definition, and the definition is what is saved.
5. **Proof.** A browser test, in Chromium and Firefox, builds a report in the editor by keyboard and by pointer, under the policy the server sends, and fails on any policy violation. It also fails when the style sheet is not the one the library would add, and it checks that a page set up without items 2 and 3 is caught, so the test cannot pass by seeing nothing.

### Blocks of a report

> The first part of `RS3-02`: the blocks and the way between them and a definition. The second part is "Page of the block editor".

1. **One contract.** What is saved is the definition of "Report definition", version 2, and the blocks are a view of it. No position, color, or fold of a block is saved. Opening a definition and reading the blocks back gives the same definition, for every definition the server accepts, except two kinds the editor refuses to open instead of changing them: one with a number over 2^53, which a browser cannot hold, and one with a part that has no block yet. Today every part has one.
2. **From the model.** `GET /equipe/relatorios/estudio/blocos` gives, as data and in the language of the interface, the entities of the report model with their fields, relations, and lists; the tests and measurements of each type of field; the names in each list a value is picked from; and the texts of the blocks. A field or an entity added to the model appears in the editor with no change to it. It needs the permission of the Studio, and it leaves out the fields and the entities the account is not permitted to see, with the relations and lists that lead to them. A report that names one opens with the name as the definition has it, and says what is missing there.
3. **What there is.** One block is the report, and there is one: the list of its rows, or the summary by group. It names the entity, and holds stacks of the others: questions, columns, levels of sorting, measures, and conditions. Rows are sorted by any field. A summary is sorted by its groups and measures, and the block offers only those; when one of them becomes another, the order follows it. A summary can also say which of its lines stay, by what they measure, shown or not: those conditions are of measures, and the ones of the rows are of fields. The groups of conditions serve both, and neither sort fits among the other. A measure that says nothing of a field just chosen becomes one that does. A count and a sum are offered twice, as they are and as a percentage of the whole report. After a day come its parts in the same choice, as `Last seen: month`. A summary has a place for one more field, whose values become columns, a place for one chart, which offers only the measures it can draw, and a box for the last line with its totals; for a list of rows, a block names each column to add up, and offers only those that can be. What a report cannot have twice, such as a column of the same field, is said on its block. A column of a list says which list of the row, which of its rows count, and what is read of them: joined in one text, counted, or measured. Rows are sorted by it as by a field, and the order follows it when the columns change places. A summary takes none. A condition tests a field, or what the rows of a list come to, or is "all of these", "any of these", "not true that", or "has at least one", for the rows of a list. A value is typed, picked by name, a day counted from the run, or the answer to a question.
4. **What is offered.** Each field offers the tests that say something of it: the order of two locations says nothing, since it would be the order of their numbers. A definition from a file can still use one, and it opens with it. Two or more conditions in one place mean "all of these", with no block to say so.
5. **Choosing a field.** An Item reaches about 70 fields, its own and those of its Instance, its Work, and its branches. The choice opens a box to type in, which filters by every word typed, whatever the accents and the case, and says how many are left. It works by keyboard alone: arrows, Home and End move, Enter takes, Escape leaves the field as it was. Each field is named with the way to it (`Instance · Work · Preferred title`). A list of up to eight choices opens as a plain list. Values of long lists, such as languages, are chosen the same way.
6. **The value follows the field.** Once a field is chosen, the place of the value already has a box of its type: a list, a text, a number, a day, or an amount. Another value can be put over it, and it comes back when that one is taken away.
7. **A field with no value.** The menu of a block that names a field that can be missing adds another to read in its place, up to four in all. Only fields of the same type are offered.
8. **Questions.** A question is a block with its title. A comparison takes "the answer to" it. The name that joins the two in the definition is made by the editor and is not shown; two questions never share one.
9. **What is not finished.** Reading the blocks says each place where something is missing (a field not chosen, an empty group, a block left outside the report) with the block it is in, and gives no definition until there is none. "Mistakes, result, and unsaved work" is how the page shows it.
10. **Out of scope.** The entities of loans and patrons (`RS4`), which come with the model.
11. **Proof.** A browser test, in Chromium and Firefox, opens and reads back every report of the acceptance corpus that phase R1 delivers, every template of version 1 that converts, and reports drawn at random from the model among those that have a block for every part. It also proves that what has no block is refused, with the report that was there kept. It chooses a field by typing and builds a condition with keys alone, under the policy of the staff pages.

### Page of the block editor

> The second part of `RS3-02`.

1. **Where.** **Report from blocks** on the page of the Studio opens an empty board at `/equipe/relatorios/estudio/montar`. A report of one's own in version 2 of the format opens as blocks at `/equipe/relatorios/estudio/{id}/montar`, from the list of reports, from the page that runs it, and from its history, which can also open an earlier revision. A report in version 1 opens converted ("One editor for the reports of the catalog"), and one in SQL opens in its own box. Another person's report is not found.
2. **Saving.** The page has the name of the report, one button, and the board. Saving writes the next revision and opens the report again, saying which revision it is. As in the form editor, the report stays private, and saving over one that is shared ends the sharing.
3. **What is not finished stays.** With an empty place, or a block outside the report, nothing is sent, and the page says what is missing ("Mistakes, result, and unsaved work", item 1).
4. **Refusals.** The server checks the definition again. A refusal gives back the page with the blocks as they were sent and says the reason: no name or a name over 100 characters, a definition over 8,192 bytes, one the server does not accept, a newer revision than the one that was opened, another report with the same name, or the limits of 100 reports for each person and 100 revisions for each report. Starting from an earlier revision and saving follows the latest one, not that one.
   - **To check first.** A new report sent with the field `check` opens on the page as it came and is not saved, and leaving asks first. The card of the assistant uses it ([assistant.md](../interface/assistant.md), section 5.19).
5. **Without scripts.** The page says that the editor needs them. Running a saved report does not.
6. **A page of its own.** The links of the staff pages change only the middle of the page. This one is always loaded whole, coming and leaving, because it holds the editor.
7. **Focus.** A new report starts at its name, a saved one at its first block, and a refusal at its reason.
8. **Out of scope.** The reports that stay in the form ("One editor for the reports of the catalog", item 4).
9. **Proof.** An integration test opens, saves, and is refused for each reason. The browser test builds a report on the page, saves it, runs it, and opens it again.

### Mistakes, result, and unsaved work

> `RS3-04`. It completes "Page of the block editor".

1. **Mistakes.** Saving or running a report that is not finished says each thing that is missing, twice: as a warning on its block, and as a line of a list above the board. A line names the block and goes to it. Both follow the changes: what is fixed leaves, and the page says when nothing is left. Nothing is marked before the first time, so building a report is not a row of complaints.
2. **Result beside the blocks.** **Run report** runs the blocks as they are, saved or not, and shows the first page of lines beside them, or under them on a narrow screen. It is the run of "Report run", with its limits, permissions, pages, and order. It leaves the same note in the history of runs, as a draft. With a personal field of a patron, the line in the History of the staff account ("Patrons in a report", item 6) says that the report was not saved yet. Files are downloaded from the page of the saved report.
3. **Questions.** A report that asks something shows its questions there first, with the same form and the same refusals as "Report questions". The answers stay for the next run, while the blocks change. Another page or another order is of the lines on the screen, not of the blocks changed since.
4. **Undo.** **Undo** and **Redo** are buttons, besides Ctrl+Z and Ctrl+Y on the board. Undoing never goes past the report as it was opened.
5. **Unsaved work.** Leaving the page asks first when the blocks or the name are not as they were opened. Undoing everything ends the question. A save that is refused leaves the work unsaved.
6. **Two versions.** When a newer revision was saved since the report was opened, the refusal offers two ways: seeing it in another tab, or saving one's own blocks over it, as the next revision. The newer one stays in the history. If yet another one comes in between, the refusal comes again.
7. **Proof.** The browser test leaves out a field and a value, finds both on their blocks and in the list, fixes them, answers a question, runs without saving, sorts the lines, undoes, is asked before leaving, and saves over a newer revision. An integration test covers the run of unsaved blocks: its refusals, its permission, and its note in the history.

### One editor for the reports of the catalog

> `RS3-05`. The form editor wrote version 1 of the format. What it could say, the blocks say.

1. **Every saved report opens in blocks.** A definition of version 1 over the catalog is converted when it is opened ("Report definition", items 10 to 13), and its one number becomes a question. Saving writes the next revision in version 2. The earlier revisions stay as they were written, and each of them opens in blocks too.
2. **The title of a report runs it.** From the list, the title opens the page that asks its questions and runs it, whatever its version, with no script needed. **Change the blocks** opens the editor.
3. **What starts a report.** An empty board, a template, a copy of a revision of one's own, a definition file, and a query in SQL turned into blocks all open the same page, unsaved. A template of a branch comes with that branch in its condition. A copy asks for a name of its own.
4. **What stays in the form.** The form over the catalog is gone. What is left is a report by circulation, patrons, or funds, saved in version 1, whose filter tests a total: that test has no block yet. It runs in the page of every report, and its **Change the blocks** opens the form. The other reports of those three open in blocks (`RS4-06`, `RS4-07`). A query in SQL has its own page, `/equipe/relatorios/estudio/sql`, for the accounts with that permission, with the fields of every source it can read.
5. **What was in the form only.**
   - **Count all matching.** Every run already says how many lines the whole report has. The division by withdrawal is a summary with one line for each value of that field, which can then be saved, sorted, and downloaded, and covers any field, not one for each source. Its bar chart comes back with the charts of phase R5.
   - **A subject, an Agent, or a language picked by its name.** The form had to turn a name into the number the old sources held. The blocks compare the heading itself, exactly or by its words, and offer the lists of languages and roles by name.
   - **Blocks to SQL.** A query in SQL reads one source of integers at a time, from the first 1,000 rows. A report of blocks reads fields of several entities, as text, dates, and names, from the whole collection, and no source holds that. The other way stays: SQL that has blocks opens as blocks.
6. **Proof.** An integration test opens in blocks every template of the catalog, a saved report of version 1 of each source, its earlier revision, its copy, and its file, and runs each saved one with the form of the page alone. Another refuses a report of the catalog sent to the old form. The browser test opens one of them, saves it, and runs it, and answers its question with scripts off.

### Building with keys alone

> `RS3-06`. A person has not built a report in a validation session yet: this awaits N4.

1. **No step needs a pointer.** From the page of the Studio, keys alone name a report, put its blocks, choose what they say, run it, answer its questions, and save it.
2. **Where the keys are.** Tab enters and leaves the board. In it, arrows go from a block to its fields and places, T opens the groups of blocks, and Enter takes a block and puts it where the keyboard was. A block taken from a group lands in the place that was chosen, not beside the report.
3. **What is typed whole comes first.** In a choice with a box to type in, an offer that begins with all that was typed comes before one that only has its words: "has a value" before "has no value".
4. **Proof.** A browser test, in Chromium and Firefox, presses keys and does nothing else. It builds, runs, and saves three reports of the [acceptance corpus](report-acceptance-corpus.md): the Items in a range of call numbers (C-21), the 50 publishers with the most titles (C-24), and the overdue loans, with the patron and the days, longest overdue first (C-05). It compares the lines with those of a small library and the saved definition with the one expected.

### Texts of the library

> `RS3-03`. The texts of the blocks are in "Blocks of a report", item 2.

1. **Written here.** The library has its own texts: menus, keys, and what a screen reader says. Its Portuguese file has 262 of 705 in English, most of them those of the keyboard and the screen reader. The editor uses none of that file: each text it can show or say comes from Fluent, in both languages, with the other data of the editor, so `check-terms` reads it.
2. **What they say.** A part of the editor has one name: board, group of blocks, block, stack, place. The names of keys stay as they are written on a keyboard.
3. **What is left out.** Texts of what the editor does not have: variables, procedures, comments, a trash can (undo brings a deleted block back), and blocks that change shape in a window of their own.
4. **Proof.** The browser test of the blocks fails when the library asks for a text that is not given, and reads every text and label of the editor in Portuguese, open menus included, looking for one that is written the same in English and is not in a short list of words both languages share.
