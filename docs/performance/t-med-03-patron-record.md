# T-MED-03: why the patron record grew with the library

Item `T-MED-03` of the [evolution roadmap](../architecture/03-reconstruction-strategy.md#evolution-roadmap-v75-audit) asks why the patron record (the card) took 1.1 ms with 1,000 patrons and 8.8 ms with 100,000 in the Pass 3 measurement (finding M-5), before `W2-03` adds sections to the card. The acceptance proof is that the "patron record" line of `p3_measure_staff_pages` stops growing with the library.

## Cause

Statistics that describe a library of one patron. The Pass 3 measurement prepared its library through the store (one patron), closed it, and then wrote 100,000 patrons straight to the database, as a bulk load does. When the store closed, `PRAGMA optimize` gathered statistics that say `patrons` holds one row. With those statistics, SQLite's planner finds a full scan of `patrons` no dearer than a lookup and scans the whole table, even on `p.id = ?`. Two reads of the record do that, both in `PatronDesk::patron`:

| Read | Plan with statistics of one patron | Plan with current statistics |
|---|---|---|
| The patron row, its branch and category (`PATRON` in `crates/elzevir-store/src/patron_desk.rs`) | `SCAN p` | `SEARCH p USING INTEGER PRIMARY KEY` |
| The patron's guarantees (`crates/elzevir-store/src/guarantors.rs`, `read`) | `SCAN p USING INDEX patrons_by_name`, then the guarantees of each patron | `SEARCH g` by guarantor, then each patron by id |

Every other read of the record (loans, restrictions, amount owed, account, holds, cancellation reasons, the branch list, serial alerts and routing lists) stayed under 10 µs at both sizes; `PatronDesk::patron` went from 63 µs to 3.8 ms. These numbers come from a throwaway test that timed each read 30 times through the store, at 1,000 and 100,000 patrons, and printed the plans; it is not kept in the repository.

The statistics never correct themselves. `PRAGMA optimize` at shutdown only looks again at a table whose statistics the writer's own connection used to plan a query in that session. The record's reads run on the read pool, and rows loaded while the store is closed are not seen by any connection, so the statistics of one patron stay until something runs `ANALYZE` by hand.

On `main` before this change, `p3_measure_staff_pages` no longer showed the growth, because its seed (written for `W1-20`) closes the store before any patron exists. An empty table gets no statistics, and the planner falls back to its defaults, which assume a large table. The measurement now seeds the statistics of a one-patron library, as Pass 3 did.

## Fix

`Store::open` runs `PRAGMA optimize = 0x10012` on the writer's connection before the writer thread and the read pool start (`refresh_statistics` in `crates/elzevir-store/src/writer.rs`; specification in [store-shutdown.md](../specs/operations/store-shutdown.md), "Statistics on opening"). It checks every table, analyzes again the ones whose row count changed tenfold since their statistics were gathered, and samples a bounded number of rows per index. No schema change, no query rewritten, and no new index. It is the opening routine that SQLite recommends for long-lived connections, in the same place as the existing `PRAGMA optimize` at shutdown, so a future engine without it has one call to replace.

Opening the 100,000-patron library took 7.2 ms with the refresh, and 4.2 ms when opened again with nothing to analyze (one throwaway run each, release profile).

A unit test keeps the proof: `opening_the_store_refreshes_statistics_left_by_a_tiny_library` in `crates/elzevir-store/src/patron_desk.rs` builds statistics of one patron, loads 2,000 more with the store closed, checks that both reads scan `patrons` before the store opens, and checks that neither does after.

## Measurement

```sh
cargo test --release -p elzevir --test patron_search_measure p3_measure_staff_pages -- --ignored --nocapture
```

One run of each, on 2026-12-20, on `main` at `51eb0f4`, release profile, in a cloud container with four cores of an Intel Xeon at 2.30 GHz. Thirty requests per page, whole requests seen by the client on the loopback interface. "Before" is the same build with the refresh call commented out. Median and 95th percentile, in milliseconds.

| Patron record | 1,000 patrons | 20,000 patrons | 100,000 patrons |
|---|---|---|---|
| Pass 3 (audit revision `4c70676`) | 1.1 / 1.5 | 1.9 / 4.3 | 8.8 / 10.7 |
| Before (statistics of one patron) | 0.9 / 1.6 | 1.6 / 2.0 | 6.4 / 7.2 |
| **After** | 1.0 / 1.8 | 1.3 / 1.6 | **1.1 / 2.0** |

The record no longer grows with the library. The other lines of the same test were not the subject of this item: the search by a name one patron has still reads every patron (W2-08), and the vendor list still draws every vendor (M-3).

## What this does not cover

- **Rows loaded while the store is open** keep the statistics of the opening until the store opens again. A large import into a library that already had statistics, with the server running, can still meet stale plans in that session. No such case was measured. The batch items that come next (`W2-23`, `W3-04` to `W3-06`) are where it would show; `T-MED-01` measures the writer queue under those loads.
- **Only the record** was examined plan by plan. Other pages that join `patrons` were not, though the refresh applies to every table.
- The record measured is that of a patron with no loans, holds, fines or guarantors, as in Pass 3. A patron with many of each was not measured.
- Windows, a spinning disk and a network between desk and server were not measured (`T-MED-05`).
