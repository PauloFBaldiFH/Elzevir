# ADR 0048: Confirming a whole recipe import at once

- **Status:** accepted (Paulo, 2026-12-25), with the four deliveries in this
  order. Proposed the same day in PR #1976.
- **Changes:** point 5 of [ADR 0016](0016-recipe-catalog-write.md)
  (one page of 1,024 rows for each confirmation), and one case more in point 4
  (rows of the source with the same identifier). The other points stay.
- **Builds on:** the [measurements of step 6b](../evidence/import-v4/scale/README.md),
  [undoing an import](../specs/catalog/undoing-an-import.md) and
  [ADR 0017](0017-import-preserved-data-and-lineage.md) (lineage).
- **Specification it changes:** [import recipe](../specs/catalog/import-recipe.md),
  "Writing a recipe".

## Context

A recipe is written in pages of 1,024 titles, and a person reviews and
confirms each one. That was right for a first write, when nobody had seen a
recipe reach the catalog. At scale it has three problems.

1. **Nobody reads 977 pages.** A million titles are 977 reviews and 977
   confirmations. The machine needs about six minutes for them. A person who
   presses the same button hundreds of times stops reading, so the review
   protects least where it matters most. A script that approves each page by
   itself already works on the command line, and then nobody has seen
   anything.
2. **What is wrong at the end is seen at the end.** Page 900 is reviewed
   after 899 pages are in the catalog. If it holds a row that cannot be
   written, the import stops there.
3. **A page holds the desk.** It is one transaction of about 0.3 s, and a
   loan that arrives then waits for it. The budget of the desk is 50 ms.

**A result that depends on where a page ends.** Two rows of the source can
have the same ISBN. A page compares its rows with the catalog, and not with
each other. Run on 2026-12-25, before this decision, with 1,100 fictional titles matched by ISBN
([script](../evidence/import-v4/scale/repeated_isbn.py)):

| Rows with the same ISBN | Result |
| --- | --- |
| 10 and 20, on the same page | Two records |
| 10 and 1,050, on two pages | One record; row 1,050 is tied to that of row 10 |
| 10, 20 and 1,050 | Page 1 makes two records, and page 2 is refused: the ISBN is ambiguous |

In the third case the import cannot go on, because after a written page the
matching choice cannot change either: it has to be undone and started again
without matching. Any other page size would move these
cases to other rows, so this has to be settled here.

## Decision

Confirming page by page stays. A second way is added: **review everything,
confirm once, and let Elzevir write it in small parts that can be stopped and
undone.**

### Before the confirmation

1. **The review reads every row and writes nothing.** It covers all rows
   still to be written, with the same rules as a page. A million rows should
   take one or two minutes, estimated from the 0.04 to 0.06 s of each page
   review; a long one shows how far it is.
2. **What the person sees:**
   - how many titles, copies and links there are of each outcome: new,
     already imported, matched, different and refused;
   - every refused row and every different row, by number and reason, 100 to
     a page, and never cells of the source;
   - the first records as they will be written, and ten others spread evenly
     over the source, since the first rows of a file are rarely the odd ones;
   - which columns are kept and which files of the set are not, as today;
   - when the last backup was made, and that the import can be undone by its
     number.
3. **Nothing is refused in the middle.** If the review finds one refused row,
   the whole import cannot be confirmed. The person changes the recipe or the
   matching choice and reviews again. This is the rule of a page today, for
   all pages, and it is known before the first write.
4. **Rows of the source are compared with each other.** A row whose
   identifier, under the chosen rule, already appeared in an earlier row is
   *matched* to the record of that row, and the review counts it so. The
   table above then gives one record in its three lines. "Create a record
   even when one matches" makes one for each row, as today. This also holds
   page by page, so both ways give the same catalog.

### The confirmation

5. **One confirmation, for what was seen.** The button says how many titles it
   writes. The stamp covers the person, the set and its revision, the recipe,
   the matching choice, the first row and the outcome of every row. The
   confirmation is kept in the database, with who gave it and when.

### While it writes

6. **Small parts.** Each part is one transaction, with its cursor, and only
   one waits in the writer's queue at a time, so the desk goes between two of
   them. The first size to measure is 64 titles. The size is the largest that
   keeps the 95th percentile of a loan under 50 ms. The import takes longer
   than with pages of 1,024, and the measurement says how much.
7. **Each row is judged again when its turn comes**, because the library goes
   on working meanwhile. The import does what the person saw, or less:

   | The review said | At its turn | What happens |
   | --- | --- | --- |
   | new | matched, already imported or different | It follows the rule of what it is now, creates no record, and is listed |
   | already imported, matched or different | another of these three | The same |
   | anything but new | new, because someone deleted the record | Not written; the import stops before that part |
   | anything | refused | The import stops before that part |

8. **It runs by itself in the server**, as a long undoing does. The page shows
   how far it is, and the person may leave it. There is one at a time in each
   library. On the command line the command waits until the end.
9. **What stops it.** The person presses "Stop"; a row of the table above; the
   disk is full or the writer refuses; the person who confirmed loses the
   permission; the set, the recipe or the version of Elzevir changes; the
   server closes. The part under way is whole or absent, and what was written
   stays.
10. **Going on is a person's act.** Nothing starts again by itself, not even
    when the server opens. The page says why it stopped and how many rows are
    left. The same person goes on with the same confirmation, unless a row,
    the recipe or the version was the reason; then the rest is reviewed and
    confirmed again. So does another person.

### Afterwards

11. **Rows that differ are never written over**, as today. They are in the
    review and in the report at the end, by number, with the properties that
    differ and whether the source or the catalog changed. The report also
    lists each row whose outcome changed between the review and its turn.
12. **Undoing.** The import has one number, whatever the number of parts, and
    is undone whole by it, also when it stopped midway, by the rules that
    exist: what is on loan, on hold or edited since stays and is listed. A
    million titles take about half an hour to undo, estimated from the
    measured rate.
13. **Patrons stay page by page.** An import of patrons has no number and
    cannot be undone that way, so nothing would protect the library from one
    wrong confirmation of them. It would need its own decision.

## What changes in ADR 0016

| ADR 0016, point 5 unless said | With this decision |
| --- | --- |
| A confirmation writes one page | It writes one page, or everything that is left |
| At most 1,024 rows in a transaction | The same for a page; the small part of item 6 for the whole |
| The page is refused if the catalog changed since the review | The same for a page; for the whole, the table of item 7 |
| Point 4: a row is matched to a record of the catalog | Or to that of an earlier row of the source with the same identifier |
| A failed page leaves nothing, and the next one resumes at the cursor | The same, for each part |

## Consequences

- The person decides once, over the whole, with the refused rows known before
  anything is written.
- What the library loses is the exact promise of a page, that nothing in the
  catalog changed since the review. Item 7 replaces it by a weaker one: never
  more than was seen.
- One wrong confirmation writes a million titles instead of 1,024. Against
  that stand the review of every row, "Stop" and the undoing.
- A migration keeps the confirmations and their state.
- A long import and a long undoing use the same way of running.

## Alternatives considered

- **Leave it page by page.** It is safe for small sources, and stays for them.
  For large ones the person approves without reading, or a script does.
- **One transaction for everything.** All or nothing is easy to explain, but
  the writer would be held for minutes and no loan would go through.
- **Larger pages.** Fewer confirmations, and a longer wait at the desk.
- **Review only a sample.** Faster, but the refused rows would appear in the
  middle of the writing.
- **Skip the refused rows and go on.** The person would get a catalog with
  holes and a list to solve later. A row left out has to be a choice made in
  the recipe, as with orphan references.
- **Write over the rows that differ.** ADR 0016 left it out because an edit
  made in Elzevir would be lost, and that reason stands.
- **Stop at any change in the catalog.** It keeps the exact promise, but a
  library that is open changes its catalog all the time, and a long import
  would never end.
- **Import into a copy of the database and swap it.** The loans made meanwhile
  would be lost.

## Deliveries

1. Rows of the source compared with each other (item 4), page by page. Done:
   the script now gives one record in the three lines of the table.
2. The review of everything, on the command line and in Staff. Done.
3. The confirmation and the writing in parts on the command line, with the
   size of a part measured beside the desk, and the failure tests of 6c.
   Done: a part has 64 titles, with a checkout waiting 33 ms at the 95th
   percentile ([T-MED-01](../performance/t-med-01-writer-queue.md)).
4. The same in Staff: progress, "Stop", going on and the final report. Done.
