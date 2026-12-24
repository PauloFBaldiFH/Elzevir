# Card RS7-01: what it costs to give SQL mode whole relations

SQL mode runs what an operator writes in an isolated database, over a copy of the first 1,000 rows of one source ([ADR 0009](../adr/0009-report-studio.md)). Card `RS7-02` ([doc 03](../architecture/03-reconstruction-strategy.md), "Report Studio: phases R5 to R8") puts the relations of the report model there, so that a statement can join them. This record says how long such a copy takes and how much memory it needs, relation by relation, before any limit is set. Nothing in the product changed; the measurement is one ignored test.

## How it was measured

The ignored test `published_relations_cost` ([`publish.rs`](../../crates/elzevir-store/tests/report_engine_cost/publish.rs)) uses the fictional library of the [record of phase R0](report-engine-cost.md) and adds what that one lacks: Hubs, two subjects and a language for each Work, related Works, and two identifiers for each Instance.

A relation is an entity of the report model with all its fields, and one more column for each row it leads to, with the key of that row. It is read by what the compiler of block reports emits, for an account with every permission and 20 granted branches, on a read connection like the store's, and inserted in a new database with its key declared. Two things vary:

- **Which columns are copied.** All of them, or only those a statement reads. SQLite says which: the statement is prepared over empty relations, and its authorizer reports each column.
- **Where the copy is kept.** In memory, or in a temporary database (opened with an empty name), which SQLite keeps in a small cache and writes to a file of its own when it does not fit.

Seven statements that an operator could write are then run over the copy, from "Items by branch" to a join of four relations.

```sh
cargo test --release -p elzevir-store --test report_engine_cost published -- --ignored --nocapture
```

One run on 2026-12-23, release profile, bundled SQLite 3.54.1, in a cloud container with four cores, 15 GB of memory, and a virtual disk, from `main` at `2ba6e7e2`. It takes five and a half minutes. The test asserts that every Item and every loan was copied, and nothing about speed. Each time is of one copy, not a median. An earlier run gave times within a third of these, and the same sizes.

## Results: a relation with every column

Milliseconds to copy to a temporary file, for a library of each size, and the size of the copy at the largest one. To memory it takes the same time, within the noise of one run.

| Relation | Columns | Rows at 2,000,000 Items | 30,000 | 300,000 | 2,000,000 | Copy, MB |
|---|---|---|---|---|---|---|
| `item` | 32 | 2,000,000 | 140 | 2,252 | 8,742 | 153 |
| `instance` | 18 | 200,000 | 34 | 346 | 1,362 | 16 |
| `work` | 12 | 200,000 | 22 | 239 | 913 | 9 |
| `hub` | 8 | 20,000 | 11 | 116 | 480 | 1 |
| `agent` | 4 | 40,000 | 1 | 9 | 35 | 1 |
| `subject` | 6 | 40,000 | 1 | 10 | 45 | 2 |
| `contribution` | 6 | 266,666 | 6 | 68 | 259 | 4 |
| `work_subject` | 3 | 400,000 | 7 | 79 | 332 | 5 |
| `work_language` | 5 | 200,000 | 7 | 85 | 315 | 5 |
| `work_relation` | 5 | 10,000 | 0 | 3 | 14 | 0 |
| `identifier` | 7 | 400,000 | 12 | 141 | 530 | 12 |
| `branch` | 6 | 20 | 0 | 0 | 0 | 0 |
| `loan` | 20 | 4,100,000 | 441 | 3,431 | 22,973 | 1,064 |
| `patron` | 21 | 100,000 (10,000 in the smallest) | 50 | 337 | 299 | 14 |

**Memory.** Copied to memory, the process grew by the size of the copy: 159 MB for `item` and 1,135 MB for `loan` at the largest size. Copied to a temporary database, it did not grow by a measurable amount with any relation at any size.

## Results: only the columns a statement reads

Milliseconds to copy and then to answer, in a temporary database.

| Question | Relations and columns read | 30,000 | 300,000 | 2,000,000 | Copy, MB |
|---|---|---|---|---|---|
| Items by branch | 2, 4 | 26 + 9 | 164 + 80 | 1,053 + 569 | 21 |
| Every Item with title and author, the first 100 | 4, 11 | 46 + 4 | 288 + 32 | 1,777 + 204 | 75 |
| Loans of one month, by day | 1, 1 | 125 + 5 | 821 + 35 | 4,652 + 234 | 194 |
| The 50 most lent Works | 4, 7 | 178 + 74 | 1,647 + 1,252 | 11,071 + 11,626 | 169 |
| Overdue Items with the patron, the first 100 | 3, 10 | 241 + 4 | 2,142 + 31 | 13,801 + 190 | 297 |
| Items never lent | 2, 3 | 157 + 56 | 1,570 + 1,057 | 10,838 + 9,292 | 153 |
| Works with more than one contribution | 1, 1 | 3 + 0 | 22 + 3 | 151 + 21 | 3 |

In memory the copies take as long and the answers are the same or a little faster; the one clear difference is the 50 most lent Works at the largest size, 6.3 s to answer against 11.6 s.

**Steps.** ADR 0009 interrupts a statement after 100 thousand steps of SQLite's virtual machine. With 30,000 Items these statements took from 69 thousand to 1.2 million; six of the seven would be interrupted. With 300,000 they took from 0.7 to 12 million, in at most 1.3 s.

## What follows for the limits of SQL mode

1. **Whole relations are affordable, if only the columns read are copied.** A single library is answered in at most a quarter of a second and a large one in at most 3 seconds. Copying every column instead would cost a large library 2.3 s for `item` and 3.4 s for `loan`, before any answer.
2. **The copy belongs in a temporary database, not in memory.** It takes the same time and its memory does not grow. Two runs at once over the loans of a network would otherwise need over 2 GB if a statement reads every column.
3. **The limit of 1,000 rows and that of 100 thousand steps go together.** A statement over whole relations needs millions of steps, and what a step costs varies with what it does. The limit that says something to a person is time. The deadlines of block reports serve: 5 seconds for a page, 60 for a file, for the copy and the answer together.
4. **What meets the deadline.** With those limits every question above is answered on the page up to 300,000 Items. At 2,000,000 the catalog still is; of the four that read loans, the count of one month answers in 4.9 s, at the limit, and the others are refused on the page and fit in a file, the slowest in 23 s.
5. **The copy needs a limit of its own**, because it is on the disk of the library: 512 MB holds every question here and refuses only the whole of `loan` at the largest size.
6. **A condition does not make a copy smaller.** One month of loans copies the day of every loan. Block reports read only that month, in 1.3 s with title and branch at the largest size, so the page should send people there when blocks can ask the same.

## What this record does not show

- **The entities still to come.** The model has 14 today. Holds, account lines, transfers, notices, acquisitions, and serials (`RS4-04` to `RS4-09`) have fewer rows than the loans of a library, so no longer copies are expected, but they were not measured. The test takes each one as it enters the model; the library needs rows for it.
- **Real text.** Titles here have equal length, there are no summaries, few notes, and no class or content statement on a record, which `instance` works out for each row. Copies of a real catalog are larger.
- **The desk beside it.** A copy holds one read snapshot while it lasts. What a held snapshot does to the writer is in the [record of phase R0](report-engine-cost.md), and `RS8-02` repeats it through the real store.
- **A slow disk.** The temporary file was written to a virtual disk with free memory to cache it.
