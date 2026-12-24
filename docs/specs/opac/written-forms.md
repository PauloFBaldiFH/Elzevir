# The form of dates, times and amounts (v0)

> Status: v0, evolution roadmap item `W4-10`, part 4b ([language of each visitor](language.md)). Based on Koha's `dateformat`, `TimeFormat` and `CurrencyFormat`. Written before the code.

Until now the language of the page decided how a date and an amount are written. A library may want another form: a Portuguese page with `1,234.56`, an English one with `31/12/2026`.

## 1. Behavior

1. **One choice of the library, for everybody.** Three forms, of the date, the time and the amount, hold in every language: the OPAC, the staff pages, the notices sent and printed, the slips and the reports on the screen. They take effect at the next page and the next notice.
2. **The forms.**
   - Date: as the language does (`31/12/2026` in Portuguese, `2026-12-31` in English), `31/12/2026`, `31.12.2026`, `12/31/2026`, `2026-12-31`.
   - Time: `15:05` or `03:05 PM`.
   - Amount: as the language does (`1.234,56` in Portuguese, `1,234.56` in English), `1.234,56`, `1,234.56`, `1 234,56`, `1'234.56`. The space does not break the line.
3. **Nothing changes until somebody chooses.** The start is the language's form and the 24 hours. The amounts of a patron's account group the thousands only once a form is chosen, as they were written before. Two things are corrected on the way: the notes of the board, and the last day of the enrolment on the patron's account, had the day first in every language, and now have the form of the page's language, as the rest of the page does.
4. **What a script writes** follows the same choice: the moments of a record's History, which go on in the viewer's time zone, and the day of a block of a report.
5. **What the staff type.** The mark before the cents, in every field that takes a number with decimals, is the one of the chosen form, and thousands may be grouped with the mark the form uses, spaces and apostrophes too. A field shows an amount without grouping, so saving it again changes nothing. The amounts of the patron's account take either mark, as before.
6. **On the screen.** The page Appearance ([appearance](../interface/appearance.md), item 6) has the group "Dates, times and amounts", each choice shown by an example. `POST /equipe/admin/aparencia/formas` runs `appearance.forms`, with the permission **portal and appearance**, the version it read (a version that changed meanwhile is refused and the form keeps what was chosen) and an entry in the History of the appearance. Three columns of the `appearance` row keep it: `date_form`, `time_form` and `amount_form`.

## 2. Edge cases

- Midnight is `12:00 AM` and noon `12:00 PM`.
- A due date at the end of the day (23:59) says the day alone, in both forms of the time.
- `1,234.56` typed while the form is `1.234,56` is refused, never read as another amount.
- A posted name that is no form: 422, nothing written.
- A record already shown was kept as rendered: it is rendered again after the change.

## 3. Origin in Koha

- `dateformat` (`us`, `metric`, `iso`, `dmydot`), `TimeFormat` (`24hr`, `12hr`) and `Koha::DateUtils::output_pref`, with `as_due_date`.
- `CurrencyFormat` (`US`, `FR`, `CH`) and `Koha::Number::Price`.

### Intentional differences

- Koha has no "as the language does": one form holds for every language from the start. Here it is the start, and the switch brings Koha's form as a choice.
- `1.234,56`, the form of Brazil, does not exist in Koha: its libraries choose `FR` and get a space between the thousands.
- In Koha what the staff type is always read with a point, whatever the form shown. Here the field reads what the page shows.

## 4. Out of scope

- The fields where a day is picked, which the browser draws in its own way.
- Files and protocols, which programs read: CSV and spreadsheets, MARC, the API, OAI-PMH, SRU, SIP2 fields.
- The date on a patron card, whose design has its own choice ([patron cards](../circulation/patron-cards.md)).
- The symbol of the currency, which belongs to the currency of [acquisitions](../acquisitions/vendors.md).
