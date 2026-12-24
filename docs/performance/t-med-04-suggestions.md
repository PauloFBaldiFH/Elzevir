# T-MED-04: suggestions at every keystroke with 100,000 records

Item `T-MED-04` of the [evolution roadmap](../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit) is a gate before the suggestions of the top bar (`W4-20`): it asks whether the catalog's index and the authorities' index can answer every letter typed. The budget is the one of a partial search answer: a 95th percentile below 50 ms on the server ([listing.md](../specs/catalog/listing.md)).

**They can.** With everything asked at once (titles, agents and subjects), the slowest group has a 95th percentile of 19 ms, and 21 ms with four people typing at the same time.

## How it was measured

The bench `suggestions` (`crates/elzevir/benches/suggestions.rs`) types 60 titles, 60 names and 60 subjects letter by letter, from the second letter to the fourteenth, and asks each question once per letter, with no wait between letters. The catalog is the one of the other benches: the staff export repeated up to 100,000 records, with 56,377 agents and 72,776 subjects.

Two things in it are fictional on purpose:

- **The headings the authorities' index holds.** The distinct headings of the bench catalog all begin with the same word. The bench indexes each authority under a made-up name or subject instead, drawn from Brazilian surnames, forenames and topics, the common ones far more often than the rest.
- **The titles are only 200, each in 500 records.** So a title typed matches at least 500 records, more than in a real catalog.

```sh
ELZEVIR_BENCH_RECORDS=100000 ELZEVIR_BENCH_TERMS=distinct cargo bench -p elzevir --bench suggestions
```

One run on 2026-12-24, in a cloud container with four cores of an Intel Xeon at 2.10 GHz. The times are of the search and of reading its rows, without the HTTP request and without drawing the list. The bench asserts nothing about speed, because machines vary.

## Results

In milliseconds. Agents and subjects are the six suggestions the record form already shows. "A page with its rows" is the public search, 20 records with everything their lines need, so it costs more than six titles would.

| Question | Letters | Runs | p50 | p95 | p99 | Slowest |
|---|---|---|---|---|---|---|
| Agents by heading | 2 | 60 | 4.0 | 11.3 | 15.3 | 15.3 |
| Agents by heading | 3 and 4 | 120 | 2.3 | 4.3 | 4.9 | 5.0 |
| Agents by heading | 5 to 14 | 509 | 1.3 | 3.0 | 4.5 | 6.7 |
| Subjects by heading | 2 | 60 | 4.3 | 9.2 | 11.9 | 11.9 |
| Subjects by heading | 3 and 4 | 120 | 3.1 | 6.9 | 7.6 | 8.3 |
| Subjects by heading | 5 to 14 | 481 | 3.3 | 9.6 | 10.0 | 10.3 |
| Titles, a page with its rows | 2 | 48 | 2.7 | 6.8 | 10.1 | 10.1 |
| Titles, a page with its rows | 3 and 4 | 118 | 1.7 | 4.5 | 5.9 | 8.3 |
| Titles, a page with its rows | 5 to 14 | 488 | 2.2 | 4.4 | 5.6 | 7.7 |
| Titles, agents and subjects together | 2 | 168 | 8.5 | **19.1** | 24.4 | 24.9 |
| Titles, agents and subjects together | 3 and 4 | 358 | 6.9 | 14.6 | 17.4 | 21.1 |
| Titles, agents and subjects together | 5 to 14 | 1,478 | 6.0 | 17.3 | 21.7 | 24.7 |
| The same, four people at once | 2 to 14 | 2,004 | 7.5 | **20.5** | 26.6 | 45.4 |

## What the numbers say

- **`W4-20` can be built on the two indexes as they are**, with no new index and no stored reading.
- **The cost of a heading follows how many headings match.** An earlier run kept the bench catalog's own headings, nearly all beginning with the same word: typing that word cost 104 to 114 ms at the 95th percentile, over the budget. No real catalog looks like that, but one with several times more authorities would come nearer to it with two letters typed.
- So `W4-20` starts suggesting at the third letter, and the browser waits for a short pause in the typing before it asks. Neither is needed for the budget at this size; both keep a small computer free for the desk.
- Not measured: the HTTP request, the drawing of the list, catalogs above 100,000 records, and a computer slower than this one.
