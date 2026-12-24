# ADR 0035: SQL mode reads the relations of the report model, patrons included

- **Status:** accepted. That SQL mode publishes patron fields, to whom, and
  how it is noted is Paulo's decision of 2026-12-23 (choice 3 of
  [doc 03](../architecture/03-reconstruction-strategy.md), "Report Studio:
  phases R5 to R8"). How it is built, and the numbers of decision 5, are
  set here from the measurement of card `RS7-01`.
- **Amends:** [ADR 0009](0009-report-studio.md), in the parts named under
  "What changes in ADR 0009". Its trust boundary stays: what an operator
  writes never runs on the library's database.
- **Follows:** [ADR 0027](0027-compiled-report-queries.md), which kept SQL
  as the advanced tier over the relations the model publishes.
- **Basis:** [the cost of publishing the relations](../performance/report-publish-cost.md).
- **Specifications it governs:** [reports](../specs/operations/reports.md)
  and [LGPD](../specs/circulation/lgpd.md) (items 31 to 33a), each updated
  by the slice of `RS7-02` that touches it.

## Context

A report written in SQL reads one source of ADR 0009 at a time: a copy of
the first 1,000 rows, with identifiers, flags, and counts. Three things
follow.

1. **It answers about a sample.** Block reports stopped doing that with
   `RS1-08`; the advanced tier is now the less exact one.
2. **Joining samples would give wrong answers, not small ones.** The first
   1,000 loans and the first 1,000 Items have few rows in common, so a join
   of the two describes nothing. Joins need whole relations.
3. **It has no patron**, by decision: ADR 0009 copies no patron data. Since
   then Paulo approved patron fields in reports, behind the permission, the
   granted branch, and History (2026-12-21), and block reports have them
   (`RS4-02`). The reports that libraries write in SQL in Koha are, for the
   most part, about loans and who has them.

## Decision

### 1. The relations are the report model

Every entity of the report model is a relation with the entity's name. Its
columns are the fields of the entity, with their names, and one column for
each relation to one row, with the name of the relation and the key of that
row: `item.instance` joins `instance.id`. An entry of a list has the row it
belongs to and its position. Nothing is declared twice: an entity or a field
added to the model is a relation or a column the same day.

These names are a contract from then on, because libraries write reports
against them. They follow BIBFRAME, with no MARC tag and no local code, as
the test of the model already demands.

### 2. A relation has what a block report would show

The rows and values are read by the compiler of block reports, so what the
account may see is decided in one place. A row is in a relation when a block
report could show it to that account:

- only the granted branches, for an entity that has branches;
- an entity that asks for a permission is not published to an account
  without it;
- the patron of a loan comes with the loan, whatever the patron's home
  branch, as in blocks, and only when the statement reads the column that
  leads there. Without it, `patron` has the patrons of the granted branches
  and no other, so counting it gives what blocks give.

**With the patron permission**, the personal columns are published, empty
for an anonymized patron. **Without it**, the same relations are published
without those columns: naming one is refused with the name of the field and
of the permission. This is one step wider than blocks, where a report that
uses a patron at all asks for the permission: `patron` still has the number,
the category, the home branch, and the days of enrolment, which is what a
count of patrons needs. It is what Paulo approved.

The cut is made when rows are copied. The text of the statement is never
analyzed to decide what its author may see.

### 3. Only the columns the statement reads are copied

The statement is prepared twice. First over empty relations, in a database
of its own, where SQLite's authorizer refuses what is not allowed and says
which columns of which relations the statement reads. Then those columns are
copied, in one read transaction, and the connection to the library is given
back. Only then does the statement run, over the copy.

This is SQLite reporting what it compiled, not Elzevir reading SQL. It is
also what makes whole relations affordable, and it copies the least personal
data that can answer the question.

### 4. History says which personal columns were read

The same report of the authorizer goes to the History of the staff account,
in the line a block report with personal fields writes: the report, the
personal fields, and whether it was a file. A column used only in a
condition counts as read. The line is written before anything leaves the
server; if it cannot be written, nothing is shown.

### 5. The limits follow the measurement

The authorizer that denies by default, the connection apart, one statement
that only reads, no virtual table, the size of the statement and of its
compiled program, the depth of its expressions, and two jobs at a time stay
as they are. What changes is how much may be read and for how long:

| Limit | ADR 0009 | From `RS7-02` on |
|---|---|---|
| Rows of a source | The first 1,000 | All those the account may see |
| Work of a run | 100 thousand steps or 250 ms, of the statement alone | The deadline of a block report, for the copy and the statement together: 5 s for a page, 60 s for a file |
| Where the copy is | Memory | A temporary database of SQLite, which goes to a file of its own, deleted when the run ends, when it is large |
| Size of the copy | 1,000 rows of integers | 512 MB, then refused |
| What the text may name | One source and a list of words | The published relations, joined, with names the author gives them |

A run over a limit is refused with the reason and what to do; it never
answers with part of a relation.

The measurement gives the reasons. Copying only the columns read, a library
of 30,000 Items is answered in at most a quarter of a second and one of
300,000 in at most 3 seconds; copying every column of loans alone would
take 3.4 seconds there. A temporary database takes the same time as memory
and does not make the process grow, where 4,100,000 loans whole need over
1 GB. And 100 thousand steps would interrupt six of the seven statements
tried already at 30,000 Items, so steps no longer say anything useful.

### 6. Reports already written in SQL keep running

A statement over a source of before (`inventory_v1` and the others) keeps
running as today, on its sample, and the page keeps saying so. The two kinds
do not mix in one statement. No saved report is rewritten.

## What changes in ADR 0009

| ADR 0009 | From this ADR on |
|---|---|
| "The copy excludes credentials, patron names, phone numbers, personal history" | The copy has the personal columns the report model declares, only those the statement reads, and only for an account with the patron permission. Credentials, the ID number, the staff note, and what staff wrote in the Studio stay out: the model does not have them |
| The operator must see the inventory of all branches of the institution | The copy is cut to the granted branches, so any account of the Studio with the SQL grant may use it |
| "The pool's fixed query" reads one source | The compiler of block reports reads each relation |
| The statement is prepared after the connection to the library is given back | So it is, with one step before: prepared over empty relations, to learn what to copy |
| Limits of rows, steps, and time | Decision 5 |
| Trust boundary, authorizer, limits of the statement, concurrency | Unchanged |

## Options considered

- **A. Run the operator's SQL on the library's database, behind views and
  the authorizer.** No copy, and indexes to use. Rejected: it is the
  boundary ADR 0009 chose not to have, since each new path of reading would
  need its own proof, and a mistake there reads or locks the real database.
- **B. Copy each relation whole.** Simpler, with no first preparation.
  Rejected by the measurement (below), and because it copies personal
  columns nobody asked for.
- **C. Keep the sample and allow joins.** Rejected: the answers would be
  wrong (Context, 2).
- **D. Take the filter out of the statement and apply it to the copy.** It
  would make a month of loans cheap. Rejected: it needs Elzevir to
  understand SQL, and a mistake there changes answers in silence. The block
  editor already does this well, and is the place for it.
- **E. Keep patrons out of SQL mode.** The least risk. Paulo chose
  otherwise, with the conditions of decisions 2 to 4.

## Consequences

- **SQL gives the same numbers as blocks**, which a test can show by asking
  both the same question.
- **It costs more than blocks**, always: a copy is made for each run, and a
  condition does not make it smaller. The page says so, and says to use
  blocks where they can ask the question.
- **A large network meets the deadline.** At 2,000,000 Items the history of
  loans does not fit in a page's 5 seconds. The refusal names the relations
  that were being copied.
- **Personal data can touch the disk** in the temporary database, as it does
  already in the sorts and files of block reports. The file is SQLite's own
  and is deleted when the run ends. On Linux and macOS it has no name while
  it is open; on Windows it is deleted when it is closed. No backup has it.
- **A renamed field breaks reports.** A name of the model that changes needs
  the old one kept beside it.

## Reversal

Publishing personal columns is one condition in one place; turning it off
returns SQL mode to a tier without patrons, with no saved report touched,
only refused with the reason. The sources of before are not removed by this
ADR.
