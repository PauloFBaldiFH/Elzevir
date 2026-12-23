# Loan counts on the patron record

> Evolution roadmap item `W2-26`. Koha: `members/statistics.pl`,
> `C4::Members::Statistics` and the preference `StatisticsFields`.

A page of the patron record that says, for today, how many Items the patron had
before the library opened, how many they took, how many they brought back and
how many they have now, by what the Items are. The desk uses it to check a
class's box of books or a patron who takes and returns many Items in one visit.

## 1. Rules

1. **Where.** `/equipe/leitores/{id}/contagens`, linked from the History section
   of the patron record. It needs the circulation permission, as the record
   does, and is logged as an opening of the record (`patrons.view`). An unknown
   patron answers 404.
2. **The four counts.** Each line counts loans, not Items:
   - **on loan before today:** issued before today, and still on loan or
     returned today;
   - **lent today:** issued today, returned or not;
   - **returned today:** returned today, whenever issued;
   - **on loan now:** the first plus the second minus the third, which is the
     number of loans open.

   "Today" is the library's day. A renewal does not make a loan new.
3. **The lines.** One for each combination of the fields the library chose
   (item 5) among the loans counted, sorted by their names, and a last line with
   the totals. A field the Item does not have shows as "None". An Item deleted
   after its return counts with what it was when it was deleted.
4. **Whom it can count.** A returned loan keeps its patron only while the patron
   keeps a reading history ([privacy](lgpd.md)). For the others, a loan returned
   today is in none of the counts, and the page says so. The number on loan now
   is right for everybody. The page names no title.
5. **The choice.** `circulation.loans.loan_count_fields` (Koha:
   `StatisticsFields`), in the group "Loans and due dates", changed with the
   circulation policy permission. Its values are Koha's names of five fields of
   the Item: `location` (location), `itype` (circulation policy), `ccode`
   (collection), `homebranch` (home branch) and `holdingbranch` (current
   branch). The default is Koha's: location, circulation policy and collection.
   None leaves the line of the totals alone. The columns follow the order of
   this list. It has no impact preview: it changes how a page counts, not what
   the library does.
6. **From Koha.** The switch brings the fields named by the preference. An
   empty one brings Koha's default. One that names any other column of the Item,
   such as `barcode`, is not brought and stays in the report, so nobody finds a
   column missing without notice.

## 2. Edge cases

1. An Item lent, returned and lent again to the patron today: lent 2, returned
   1, on loan now 1.
2. A patron with no loan now and none returned today: the page says there is
   nothing to count.
3. An Item lent on site counts as any other loan.

## 3. Differences from Koha

- Koha counts an Item lent twice in the day once among those lent and twice
  among those returned, so its number on loan now can be wrong, even below
  zero. Elzevir counts loans.
- Koha drops a deleted Item from every count.
- Koha asks for the permission to edit patrons. Elzevir asks for the one that
  opens the record, since the page shows less than the record does.
- Koha accepts any column of the Item. Elzevir offers the five that group
  Items; the barcode or the call number would give one line for each loan,
  which the list of loans already is.

## 4. Out of scope

- Counts of other days or periods: they are reports.
